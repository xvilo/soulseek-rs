// The web UI is embedded from `web/dist`; rebuild when a new build lands.
// `sqlx::migrate!` embeds the migrations, and Cargo can't tell on its own
// that a new migration file means building again.
fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
    println!("cargo:rerun-if-changed=migrations");
}
