//! What a chat line says once it's read: `/me` lines, and the messages
//! `SoulSync` packs so that only it can show them. Those are `!SS1!`, then
//! base64 of zlib-compressed JSON. The format is `SoulSync`'s own
//! (`core/chat_codec.py` in its repository); it packs, it doesn't encrypt.
//!
//! Anyone in a room can send these, so sizes are capped and whatever isn't
//! well formed is [`ChatContent::Unsupported`].

use std::io::Read;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::read::ZlibDecoder;
use serde::Serialize;
use serde_json::Value;

const ACTION: &str = "/me ";
const PACKED: &str = "!SS1!";
const MAX_PACKED_LEN: usize = 8192;
const MAX_JSON_LEN: u64 = 16 * 1024;
const MAX_TEXT_CHARS: usize = 4000;
const MAX_NAME_CHARS: usize = 64;
const MAX_QUOTE_CHARS: usize = 140;
const MAX_EMOJI_CHARS: usize = 8;
const MAX_TITLE_CHARS: usize = 200;
const MAX_POLL_OPTIONS: usize = 8;
const MAX_OPTION_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "type", content = "data")]
pub enum ChatContent {
    /// `/me waves`, without the `/me`.
    Action(String),
    Text(String),
    Reply {
        to: String,
        /// The start of the message it answers; may be empty.
        quote: String,
        text: String,
    },
    Reaction {
        to: String,
        emoji: String,
    },
    /// Something done in `SoulSync`, to go after the sender's name: `started
    /// a game of Chess`.
    Activity(String),
    /// Packed, but damaged or of a kind Seek doesn't know.
    Unsupported,
    /// One app telling the others something, such as a move in a game, which
    /// says nothing to a person.
    Hidden,
}

impl ChatContent {
    /// `None` when the text is to be shown as it is.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        if let Some(action) = text.strip_prefix(ACTION) {
            let action = action.trim();
            return (!action.is_empty()).then(|| Self::Action(action.to_owned()));
        }
        let packed = text.strip_prefix(PACKED)?;
        if packed.trim().is_empty() {
            return None;
        }
        Some(
            unpack(packed)
                .and_then(|message| read_packed(&message))
                .unwrap_or(Self::Unsupported),
        )
    }
}

fn unpack(packed: &str) -> Option<Value> {
    if packed.len() > MAX_PACKED_LEN {
        return None;
    }
    let compressed = STANDARD.decode(packed.trim()).ok()?;
    let mut json = Vec::new();
    ZlibDecoder::new(compressed.as_slice())
        .take(MAX_JSON_LEN + 1)
        .read_to_end(&mut json)
        .ok()?;
    if json.len() as u64 > MAX_JSON_LEN {
        return None;
    }
    let message: Value = serde_json::from_slice(&json).ok()?;
    (message["v"] == 1).then_some(message)
}

fn read_packed(message: &Value) -> Option<ChatContent> {
    let text = message["t"].as_str()?;
    if text.chars().count() > MAX_TEXT_CHARS {
        return None;
    }
    let text = clean(text, MAX_TEXT_CHARS);
    if !text.is_empty() {
        let to = short(&message["r"]["u"], MAX_NAME_CHARS);
        return Some(if to.is_empty() {
            ChatContent::Text(text)
        } else {
            ChatContent::Reply {
                to,
                quote: short(&message["r"]["x"], MAX_QUOTE_CHARS),
                text,
            }
        });
    }
    // A reaction names its message as "sender|hash of the text".
    if let Some((to, _)) = message["re"]["k"].as_str().and_then(|k| k.rsplit_once('|')) {
        let emoji = message["re"]["e"].as_str()?.trim();
        let to = clean(to, MAX_NAME_CHARS);
        let shown = !to.is_empty() && !emoji.is_empty() && emoji.chars().count() <= MAX_EMOJI_CHARS;
        return shown.then(|| ChatContent::Reaction {
            to,
            emoji: clean(emoji, MAX_EMOJI_CHARS),
        });
    }
    read_event(&message["p"])
}

/// What `SoulSync` apps tell each other to run their games, polls and so on
/// (`webui/static/chat-protocol.js` and `chat-games.js` in its repository).
fn read_event(event: &Value) -> Option<ChatContent> {
    let kind = event["k"].as_str()?;
    let name = |key: &str| short(&event[key], MAX_NAME_CHARS);
    let title = |key: &str| short(&event[key], MAX_TITLE_CHARS);
    let said = match kind {
        "gm.new" => {
            let game = game_name(&event["v"]);
            let opponent = name("o");
            if !opponent.is_empty() {
                format!("challenged {opponent} to {game}")
            } else if event["r"] == 1 {
                format!("started {game} against the room")
            } else {
                format!("started {game}")
            }
        }
        "gm.join" => "joined a game".to_owned(),
        "gm.cancel" => "called off a game".to_owned(),
        "gm.res" => "gave up a game".to_owned(),
        "poll.start" => {
            let question = some(title("q"))?;
            let options: Vec<String> = (1..=MAX_POLL_OPTIONS)
                .filter_map(|n| some(short(&event[format!("o{n}")], MAX_OPTION_CHARS)))
                .collect();
            if options.is_empty() {
                format!("started a poll: {question}")
            } else {
                format!("started a poll: {question} ({})", options.join(" / "))
            }
        }
        "poll.end" => "ended the poll".to_owned(),
        "trv.ask" => format!("asked a trivia question: {}", some(title("q"))?),
        "topic.set" => match some(title("t")) {
            Some(topic) => format!("set the topic to: {topic}"),
            None => "cleared the topic".to_owned(),
        },
        "want.share" => format!("offered {} to {}", some(title("t"))?, some(name("to"))?),
        "want.accept" => format!("accepted {} from {}", some(title("t"))?, some(name("to"))?),
        "hello" | "typ" | "np.set" | "gm.move" | "gm.state" | "gm.sync" | "gm.vote" | "gm.draw"
        | "gm.claim" | "poll.vote" | "trv.guess" | "trv.end" => return Some(ChatContent::Hidden),
        _ if ["jbx.", "watch.", "pin.", "mod."]
            .iter()
            .any(|group| kind.starts_with(group)) =>
        {
            return Some(ChatContent::Hidden);
        }
        _ => return None,
    };
    Some(ChatContent::Activity(said))
}

fn game_name(variant: &Value) -> &'static str {
    match variant.as_str() {
        None | Some("chess") => "a game of Chess",
        Some("connect4") => "a game of Connect 4",
        Some("battleship") => "a game of Battleship",
        Some("othello") => "a game of Othello",
        Some("gomoku") => "a game of Gomoku",
        Some(_) => "a game",
    }
}

fn some(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

fn short(value: &Value, max_chars: usize) -> String {
    clean(value.as_str().unwrap_or_default(), max_chars).replace('\n', " ")
}

/// The text without control characters, which could upset a terminal.
fn clean(text: &str, max_chars: usize) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max_chars)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use serde_json::json;

    use super::*;

    fn pack_bytes(json: &[u8]) -> String {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(json).unwrap();
        format!("{PACKED}{}", STANDARD.encode(encoder.finish().unwrap()))
    }

    fn pack(message: &Value) -> String {
        pack_bytes(message.to_string().as_bytes())
    }

    #[test]
    fn a_real_greeting_between_apps_is_hidden() {
        let greeting = "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB";
        assert_eq!(ChatContent::read(greeting), Some(ChatContent::Hidden));
    }

    #[test]
    fn a_me_line_is_an_action() {
        assert_eq!(
            ChatContent::read("/me drives away"),
            Some(ChatContent::Action("drives away".into()))
        );
        for plain in ["/me", "/me  ", "/meow", "say /me waves", "hello", ""] {
            assert_eq!(ChatContent::read(plain), None, "{plain:?}");
        }
    }

    #[test]
    fn packed_text_and_replies_are_unpacked() {
        assert_eq!(
            ChatContent::read(&pack(&json!({"v": 1, "t": "hi *all*", "av": 3}))),
            Some(ChatContent::Text("hi *all*".into()))
        );
        assert_eq!(
            ChatContent::read(&pack(
                &json!({"v": 1, "t": "yes", "r": {"u": "bob", "x": "any\nguide?"}})
            )),
            Some(ChatContent::Reply {
                to: "bob".into(),
                quote: "any guide?".into(),
                text: "yes".into()
            })
        );
    }

    #[test]
    fn a_reaction_names_whose_message_it_is_on() {
        let reaction = |key: &str, emoji: &str| {
            ChatContent::read(&pack(
                &json!({"v": 1, "t": "", "re": {"k": key, "e": emoji}}),
            ))
        };
        assert_eq!(
            reaction("a|b|0123abcd", "👍"),
            Some(ChatContent::Reaction {
                to: "a|b".into(),
                emoji: "👍".into()
            })
        );
        for (key, emoji) in [("bob|0123abcd", "far too long to be one"), ("bob", "👍")] {
            assert_eq!(reaction(key, emoji), Some(ChatContent::Unsupported));
        }
    }

    #[test]
    fn a_marker_with_nothing_after_it_is_what_someone_typed() {
        for typed in ["!SS1!", "!SS1! "] {
            assert_eq!(ChatContent::read(typed), None);
        }
    }

    #[test]
    fn real_game_invites_and_cancellations_are_spelled_out() {
        for (packed, said) in [
            (
                "!SS1!eNqrVipQsqpWylayUkrP1ctLLVfSUUoHcgotTdKNCyosgdwyIDc5Py8vNbnEBMhNBnLLlWrB4oY6SiVArlItAMuWE0M=",
                "started a game of Connect 4",
            ),
            (
                "!SS1!eNqrVipQsqpWylayUkrP1UtOzEtOzVHSUUoH8gstTdKNCyoslWp1lMqUrAx1lEqAokq1AH3WDhU=",
                "called off a game",
            ),
        ] {
            assert_eq!(
                ChatContent::read(packed),
                Some(ChatContent::Activity(said.into()))
            );
        }
    }

    #[test]
    fn what_people_do_in_soulsync_is_spelled_out() {
        for (event, said) in [
            (json!({"k": "gm.new", "g": "a1"}), "started a game of Chess"),
            (json!({"k": "gm.new", "v": "go"}), "started a game"),
            (
                json!({"k": "gm.new", "v": "othello", "o": "bob"}),
                "challenged bob to a game of Othello",
            ),
            (
                json!({"k": "gm.new", "v": "chess", "r": 1}),
                "started a game of Chess against the room",
            ),
            (json!({"k": "gm.join", "g": "a1"}), "joined a game"),
            (json!({"k": "gm.res", "g": "a1"}), "gave up a game"),
            (
                json!({"k": "poll.start", "q": "Best\nalbum?", "o1": "Blue", "o2": " ", "o3": "Kid A"}),
                "started a poll: Best album? (Blue / Kid A)",
            ),
            (json!({"k": "poll.end"}), "ended the poll"),
            (
                json!({"k": "trv.ask", "id": "a1", "q": "Who sang it?"}),
                "asked a trivia question: Who sang it?",
            ),
            (
                json!({"k": "topic.set", "t": "vinyl"}),
                "set the topic to: vinyl",
            ),
            (json!({"k": "topic.set", "t": ""}), "cleared the topic"),
            (
                json!({"k": "want.share", "t": "Blue", "to": "bob"}),
                "offered Blue to bob",
            ),
            (
                json!({"k": "want.accept", "t": "Blue", "to": "bob"}),
                "accepted Blue from bob",
            ),
        ] {
            assert_eq!(
                ChatContent::read(&pack(&json!({"v": 1, "t": "", "p": event}))),
                Some(ChatContent::Activity(said.into()))
            );
        }
    }

    #[test]
    fn what_only_apps_need_is_hidden() {
        for kind in [
            "gm.move",
            "gm.sync",
            "poll.vote",
            "np.set",
            "jbx.now",
            "typ",
        ] {
            assert_eq!(
                ChatContent::read(&pack(&json!({"v": 1, "t": "", "p": {"k": kind}}))),
                Some(ChatContent::Hidden),
                "{kind}"
            );
        }
    }

    #[test]
    fn what_cannot_be_read_is_unsupported() {
        let too_long = pack(&json!({"v": 1, "t": "a".repeat(MAX_TEXT_CHARS + 1)}));
        let bomb = pack_bytes(&vec![b' '; 4 * 1024 * 1024]);
        assert!(bomb.len() < MAX_PACKED_LEN, "{}", bomb.len());
        for text in [
            "!SS1!not base64",
            "!SS1!aGVsbG8=",
            &pack_bytes(b"not json"),
            &pack(&json!([1])),
            &pack(&json!({"v": 2, "t": "later"})),
            &pack(&json!({"v": 1, "t": ""})),
            &pack(&json!({"v": 1})),
            &pack(&json!({"v": 1, "t": "", "p": {"k": "poll.new", "q": "Best album?"}})),
            &pack(&json!({"v": 1, "t": "", "p": {"k": "poll.start"}})),
            &too_long,
            &bomb,
        ] {
            assert_eq!(
                ChatContent::read(text),
                Some(ChatContent::Unsupported),
                "{text:.60}"
            );
        }
    }

    #[test]
    fn control_characters_are_left_out() {
        assert_eq!(
            ChatContent::read(&pack(&json!({"v": 1, "t": "a\u{1b}[2Jb\nc"}))),
            Some(ChatContent::Text("a[2Jb\nc".into()))
        );
    }
}
