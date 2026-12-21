# syntax=docker/dockerfile:1.7
# seekd with the web UI built in. Build with `docker build -t seek .`; see
# docs/hosting.md for running it.

# The web UI is plain files, so it is built once on the build machine's own
# architecture, whatever the image is for.
FROM --platform=$BUILDPLATFORM node:22-alpine AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
# The web UI bundles the desktop app's fonts rather than keeping a copy.
COPY crates/slsk-gui/assets/fonts /src/crates/slsk-gui/assets/fonts
COPY web/ ./
RUN npm run build

FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY rust-toolchain.toml ./
RUN channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml) \
    && rustup toolchain install "$channel" --profile minimal
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY crates crates
COPY --from=web /src/web/dist web/dist
ARG TARGETPLATFORM
ARG SEEK_VERSION
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=seekd-target-${TARGETPLATFORM} \
    if [ -n "$SEEK_VERSION" ]; then export SEEK_VERSION="${SEEK_VERSION#v}"; else unset SEEK_VERSION; fi \
    && cargo build --release --locked -p slsk-daemon \
    && cp target/release/seekd /usr/local/bin/seekd
# distroless can't create folders, so they are made here with the right owner.
RUN mkdir -p /rootfs/data /rootfs/downloads /rootfs/shares

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /usr/local/bin/seekd /usr/local/bin/seekd
COPY --from=build --chown=65532:65532 /rootfs/ /
ENV SEEK_HOME=/data \
    SEEK_HTTP_LISTEN=0.0.0.0:8080 \
    SEEK_DOWNLOADS_DIR=/downloads \
    SEEK_INCOMPLETE_DIR=/downloads/.incomplete \
    SEEK_LISTEN_PORT=2234 \
    SEEK_PORT_MAPPING=false
VOLUME ["/data", "/downloads"]
# 8080 serves the web UI and the API; other Soulseek users connect to 2234.
EXPOSE 8080 2234
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/seekd"]
