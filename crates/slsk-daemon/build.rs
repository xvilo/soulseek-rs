// The web UI is embedded from `web/dist`; rebuild when a new build lands.
fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
}
