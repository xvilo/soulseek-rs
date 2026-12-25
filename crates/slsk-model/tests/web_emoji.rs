//! The web UI's emoji come from `slsk_model::emoji`. This test compares
//! `web/src/emoji.json` with it, along with what searches find, so the two
//! searches agree. After a change, run it with `UPDATE_WEB_FIXTURE=1`.

use serde_json::{Value, json};
use slsk_model::emoji::{groups, search};

const QUERIES: [&str; 14] = [
    "smile",
    "sm",
    "heart",
    "+1",
    "cat",
    "tears of joy",
    "flag",
    "netherlands",
    "music",
    "ok",
    "zz",
    "Fire",
    "dd",
    "thumbsup",
];

fn check(file: &str, wanted: &Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src")
        .join(file);
    if std::env::var_os("UPDATE_WEB_FIXTURE").is_some() {
        std::fs::write(&path, serde_json::to_string(wanted).unwrap() + "\n").unwrap();
        return;
    }
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(
        serde_json::from_str::<Value>(&saved).unwrap() == *wanted,
        "{file} is out of date. Run: UPDATE_WEB_FIXTURE=1 cargo test -p slsk-model --features emoji --test web_emoji"
    );
}

#[test]
fn the_web_ui_has_the_same_emoji() {
    let list: Vec<Value> = groups()
        .iter()
        .map(|group| {
            let emoji: Vec<Value> = group
                .emoji
                .iter()
                .map(|emoji| json!([emoji.text, emoji.name, emoji.codes.join(" ")]))
                .collect();
            json!({ "title": group.title, "emoji": emoji })
        })
        .collect();
    check("emoji.json", &Value::from(list));
}

#[test]
fn the_web_ui_finds_the_same_emoji() {
    let found: Vec<Value> = QUERIES
        .iter()
        .map(|query| {
            let emoji: Vec<Value> = search(query, 12)
                .iter()
                .map(|found| json!([found.emoji.text, found.code]))
                .collect();
            json!({ "query": query, "found": emoji })
        })
        .collect();
    check("api/fixtures/emoji-search.json", &Value::from(found));
}
