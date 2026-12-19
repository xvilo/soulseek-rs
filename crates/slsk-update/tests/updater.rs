//! The whole update against a local stand-in for GitHub. Nothing here
//! talks to the real GitHub.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use slsk_update::asset::Variant;
use slsk_update::build::BuildInfo;
use slsk_update::{Error, Outcome, Target, Updater};

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;
/// Paths that answer only after a pause.
type Delays = Arc<Mutex<HashMap<String, Duration>>>;

struct Server {
    base: String,
    routes: Routes,
    delays: Delays,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes = Routes::default();
        let delays = Delays::default();
        let (served, delayed) = (routes.clone(), delays.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (served, delayed) = (served.clone(), delayed.clone());
                std::thread::spawn(move || answer(stream, &served, &delayed));
            }
        });
        Self {
            base,
            routes,
            delays,
        }
    }

    fn delay(&self, path: &str, delay: Duration) {
        self.delays.lock().unwrap().insert(path.to_owned(), delay);
    }

    fn route(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), (status, body.into()));
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Publishes a release with one archive and a SHA256SUMS that lists it.
    fn release(&self, api_path: &str, tag: &str, commit: &str, archive_name: &str, archive: &[u8]) {
        let digest = slsk_update::sums::hex_digest(Sha256::new_with_prefix(archive));
        self.release_with_sums(
            api_path,
            tag,
            commit,
            archive_name,
            archive,
            &format!("{digest}  {archive_name}\n"),
        );
    }

    fn release_with_sums(
        &self,
        api_path: &str,
        tag: &str,
        commit: &str,
        archive_name: &str,
        archive: &[u8],
        sums: &str,
    ) {
        let json = format!(
            r#"{{"tag_name":"{tag}","target_commitish":"{commit}","assets":[
                {{"name":"{archive_name}","browser_download_url":"{}"}},
                {{"name":"SHA256SUMS","browser_download_url":"{}"}}]}}"#,
            self.url(&format!("/download/{archive_name}")),
            self.url("/download/SHA256SUMS"),
        );
        self.route(api_path, 200, json);
        self.route(&format!("/download/{archive_name}"), 200, archive);
        self.route("/download/SHA256SUMS", 200, sums);
    }
}

fn answer(stream: TcpStream, routes: &Routes, delays: &Delays) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
    }
    let path = request_line.split_whitespace().nth(1).unwrap_or("/");
    let delay = delays.lock().unwrap().get(path).copied();
    if let Some(delay) = delay {
        std::thread::sleep(delay);
    }
    let (status, body) = routes
        .lock()
        .unwrap()
        .get(path)
        .cloned()
        .unwrap_or((404, b"{\"message\":\"Not Found\"}".to_vec()));
    let mut stream = reader.into_inner();
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}

fn build(channel: &str, version: &str, api: &str) -> BuildInfo {
    BuildInfo::from_values(
        Some(channel),
        Some(version),
        Some("aaa"),
        Some("o/r"),
        Some(api),
    )
    .unwrap()
}

const STABLE: &str = "/repos/o/r/releases/latest";
const LATEST: &str = "/repos/o/r/releases/tags/latest";

fn tar_gz(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for (name, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, *data).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn updater(build: BuildInfo, variant: Variant, os: &str, target: Target) -> Updater {
    let mut updater = Updater::new(build, variant, target);
    os.clone_into(&mut updater.os);
    "x86_64".clone_into(&mut updater.arch);
    updater
}

fn installed_tui(dir: &Path) -> std::path::PathBuf {
    let exe = dir.join("slsk-tui");
    fs::write(&exe, b"old tui").unwrap();
    exe
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_newer_stable_release_replaces_the_terminal_app() {
    let server = Server::start();
    let archive = tar_gz(&[("./README.md", b"readme"), ("./slsk-tui", b"new tui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-tui-0.3.0-linux-x86_64.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    )
    .run();

    assert_eq!(
        outcome.unwrap(),
        Outcome::Installed {
            version: "0.3.0".into()
        }
    );
    assert_eq!(fs::read(&exe).unwrap(), b"new tui");
    assert_eq!(names_in(dir.path()), ["slsk-tui"]);
}

#[test]
fn release_files_may_take_longer_than_the_check() {
    let server = Server::start();
    let archive = tar_gz(&[("./slsk-tui", b"new tui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-tui-0.3.0-linux-x86_64.tar.gz",
        &archive,
    );
    server.delay("/download/SHA256SUMS", Duration::from_secs(2));
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());
    let mut updater = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    );
    updater.check_timeout = Duration::from_secs(1);

    let outcome = updater.run();

    assert!(
        matches!(outcome, Ok(Outcome::Installed { .. })),
        "{outcome:?}"
    );
    assert_eq!(fs::read(&exe).unwrap(), b"new tui");
}

#[test]
fn leftovers_of_an_interrupted_update_are_cleared() {
    let server = Server::start();
    let archive = tar_gz(&[("./slsk-tui", b"new tui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-tui-0.3.0-linux-x86_64.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());
    fs::write(dir.path().join(".seek-update-abc123"), b"half a download").unwrap();
    fs::create_dir_all(dir.path().join(".seek-update-def456/Seek.app")).unwrap();

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe),
    )
    .run();

    assert!(
        matches!(outcome, Ok(Outcome::Installed { .. })),
        "{outcome:?}"
    );
    assert_eq!(names_in(dir.path()), ["slsk-tui"]);
}

#[test]
fn a_windows_zip_is_unpacked() {
    let server = Server::start();
    let archive = zip(&[("README.md", b"readme"), ("slsk-gui.exe", b"new gui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-gui-0.3.0-windows-x86_64.zip",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("slsk-gui.exe");
    fs::write(&exe, b"old gui").unwrap();

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Gui,
        "windows",
        Target::Executable(exe.clone()),
    )
    .run();

    assert!(
        matches!(outcome, Ok(Outcome::Installed { .. })),
        "{outcome:?}"
    );
    assert_eq!(fs::read(&exe).unwrap(), b"new gui");
}

#[test]
fn a_mac_app_bundle_is_swapped_whole() {
    let server = Server::start();
    let archive = tar_gz(&[
        ("Seek.app/Contents/Info.plist", b"new plist"),
        ("Seek.app/Contents/MacOS/slsk-gui", b"new gui"),
    ]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-gui-0.3.0-macos-universal.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Seek.app");
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::write(bundle.join("Contents/MacOS/slsk-gui"), b"old gui").unwrap();
    fs::write(bundle.join("Contents/Old.txt"), b"gone after").unwrap();

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Gui,
        "macos",
        Target::AppBundle(bundle.clone()),
    )
    .run();

    assert!(
        matches!(outcome, Ok(Outcome::Installed { .. })),
        "{outcome:?}"
    );
    assert_eq!(
        fs::read(bundle.join("Contents/MacOS/slsk-gui")).unwrap(),
        b"new gui"
    );
    assert!(!bundle.join("Contents/Old.txt").exists());
    assert_eq!(names_in(dir.path()), ["Seek.app"]);
}

#[test]
fn the_latest_build_follows_the_latest_tag() {
    let server = Server::start();
    let archive = tar_gz(&[("./slsk-tui", b"new tui")]);
    server.release(
        LATEST,
        "latest",
        "bbb",
        "seek-tui-latest-linux-x86_64.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());

    let outcome = updater(
        build("latest", "latest", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    )
    .run();

    assert_eq!(
        outcome.unwrap(),
        Outcome::Installed {
            version: "latest build bbb".into()
        }
    );
    assert_eq!(fs::read(&exe).unwrap(), b"new tui");
}

#[test]
fn an_equal_version_downloads_nothing() {
    let server = Server::start();
    server.route(STABLE, 200, r#"{"tag_name":"v0.2.0","assets":[]}"#);
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    )
    .run();

    assert_eq!(outcome.unwrap(), Outcome::UpToDate);
    assert_eq!(fs::read(&exe).unwrap(), b"old tui");
}

#[test]
fn a_checksum_mismatch_leaves_the_app_alone() {
    let server = Server::start();
    let name = "seek-tui-0.3.0-linux-x86_64.tar.gz";
    let archive = tar_gz(&[("./slsk-tui", b"tampered")]);
    server.release_with_sums(
        STABLE,
        "v0.3.0",
        "bbb",
        name,
        &archive,
        &format!("{}  {name}\n", "0".repeat(64)),
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    )
    .run();

    assert!(matches!(outcome, Err(Error::Install(_))), "{outcome:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"old tui");
    assert_eq!(names_in(dir.path()), ["slsk-tui"]);
}

#[test]
fn a_release_without_this_platform_leaves_the_app_alone() {
    let server = Server::start();
    let archive = tar_gz(&[("./slsk-tui", b"new tui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-tui-0.3.0-linux-aarch64.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    )
    .run();

    assert!(matches!(outcome, Err(Error::Install(_))), "{outcome:?}");
    assert_eq!(fs::read(&exe).unwrap(), b"old tui");
}

#[test]
fn a_folder_that_cannot_be_written_fails_before_downloading() {
    let server = Server::start();
    let archive = tar_gz(&[("./slsk-tui", b"new tui")]);
    server.release(
        STABLE,
        "v0.3.0",
        "bbb",
        "seek-tui-0.3.0-linux-x86_64.tar.gz",
        &archive,
    );
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("missing/slsk-tui");

    let outcome = updater(
        build("stable", "0.2.0", &server.base),
        Variant::Tui,
        "linux",
        Target::Executable(exe),
    )
    .run();

    assert!(matches!(outcome, Err(Error::Install(_))), "{outcome:?}");
}

fn check_fails_quietly(api: &str, timeout: Duration) {
    let dir = tempfile::tempdir().unwrap();
    let exe = installed_tui(dir.path());
    let mut updater = updater(
        build("stable", "0.2.0", api),
        Variant::Tui,
        "linux",
        Target::Executable(exe.clone()),
    );
    updater.check_timeout = timeout;
    let started = Instant::now();

    let outcome = updater.run();

    assert!(
        matches!(&outcome, Err(error @ Error::Check(_)) if error.is_quiet()),
        "{outcome:?}"
    );
    assert!(started.elapsed() < timeout + Duration::from_secs(2));
    assert_eq!(fs::read(&exe).unwrap(), b"old tui");
}

#[test]
fn github_errors_fail_quietly() {
    for (status, body) in [
        (500, "oops"),
        (403, r#"{"message":"API rate limit exceeded"}"#),
        (404, r#"{"message":"Not Found"}"#),
        (200, "{ not json"),
        (200, r#"{"message":"no tag_name"}"#),
    ] {
        let server = Server::start();
        server.route(STABLE, status, body);
        check_fails_quietly(&server.base, Duration::from_secs(3));
    }
}

#[test]
fn a_refused_connection_fails_quietly() {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    check_fails_quietly(&format!("http://127.0.0.1:{port}"), Duration::from_secs(3));
}

#[test]
fn a_server_that_never_answers_times_out_quietly() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let held: Vec<TcpStream> = listener.incoming().flatten().collect();
        drop(held);
    });
    check_fails_quietly(&base, Duration::from_millis(300));
}

#[test]
fn only_an_installed_update_is_worth_a_notice() {
    assert_eq!(Outcome::UpToDate.notice(), None);
    assert_eq!(
        Outcome::Installed {
            version: "0.3.0".into()
        }
        .notice()
        .as_deref(),
        Some("Seek 0.3.0 is installed and starts next time.")
    );
}

#[test]
fn a_local_build_never_checks() {
    assert_eq!(BuildInfo::from_values(None, None, None, None, None), None);
}
