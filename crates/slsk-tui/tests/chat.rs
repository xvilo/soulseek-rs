mod common;

use common::{Harness, at_minute};
use crossterm::event::KeyCode;
use slsk_core::api::{ChatLine, Command, Event, Gap, GapReason, RoomMember, RoomSummary};
use slsk_proto::types::{UserStats, UserStatus};

fn line(user: &str, text: &str, minute: u64, incoming: bool) -> ChatLine {
    ChatLine {
        username: user.into(),
        text: text.into(),
        time: at_minute(minute),
        incoming,
    }
}

fn private(harness: &mut Harness, user: &str, text: &str, minute: u64, incoming: bool) {
    let author = if incoming { user } else { "xvilo" };
    harness.event(Event::PrivateMessage {
        username: user.into(),
        line: line(author, text, minute, incoming),
    });
}

fn member(name: &str, status: UserStatus) -> RoomMember {
    RoomMember {
        username: name.into(),
        status,
        stats: UserStats::default(),
    }
}

fn private_chats() -> Harness {
    let mut harness = Harness::logged_in();
    private(
        &mut harness,
        "erin",
        "hey, are you still sharing the Boards of Canada rips?",
        0,
        true,
    );
    private(
        &mut harness,
        "erin",
        "yes! queue whatever you like",
        1,
        false,
    );
    private(
        &mut harness,
        "erin",
        "great, thanks. This is a longer line to check that wrapping keeps the text aligned under the first line of the message.",
        2,
        true,
    );
    private(&mut harness, "frank", "got a sec?", 3, true);
    harness.event(Event::UserStatus {
        username: "erin".into(),
        status: UserStatus::Online,
        privileged: false,
    });
    harness
}

#[test]
fn actions_and_packed_messages_are_spelled_out() {
    let mut harness = Harness::logged_in();
    for text in [
        "/me waves",
        "!SS1!eNqrVipQsqpWylayUspIzcnJV9JRSixTsrI0qdVRAtKGOkolQCmlWgDnuArB",
        "!SS1!eNoNy0EKgCAQRuGrDP9aiLbeRmuooRwjtQLx7s3yffA6HvjZocJjyU0rJSZRONzwHc04hlJOUTb7LOsueohuFFIUtmGiNb9aOV0ZY/zuFRo8",
        "!SS1!eNqrVipTsjLUUSpRslJS0lEqSlWyqlbKBnKSEouLczLzUmsMDI2ME5OSU4CyQEmlD/P7livV1gIAuvkRWg==",
        "!SS1!eNqrVipQsqpWylayUkrP1ctLLVfSUUoHcgotTdKNCyosgdwyIDc5Py8vNbnEBMhNBnLLlWrB4oY6SiVArlItAMuWE0M=",
        "!SS1!eNqrVipTsjLUUSpRslJS0lEqULKqVsoGsgvyc3L08lLLgWKFQG54RmZyhkJiTlJprkJaZlFxib1SbS0A8kwR+A==",
    ] {
        private(&mut harness, "erin", text, 0, true);
    }
    harness.key(KeyCode::F(4));
    let screen = harness.render(120, 30);
    for shown in [
        "erin waves",
        "erin  Reply to bassline: count me in",
        "erin  reacted 🎧",
        "erin  started a game of Connect 4",
        "erin  Seek can't show this message",
    ] {
        assert!(screen.contains(shown), "{shown} is not in\n{screen}");
    }
    assert!(!screen.contains("!SS1!"), "{screen}");
}

#[test]
fn time_offline_shows_between_the_messages_around_it() {
    let mut harness = Harness::logged_in();
    private(&mut harness, "erin", "before", 0, true);
    private(&mut harness, "erin", "after", 30, true);
    harness.event(Event::GapRecorded(Gap {
        from: at_minute(5),
        to: at_minute(20),
        reason: GapReason::ServerDisconnected,
    }));
    harness.key(KeyCode::F(4));
    let screen = harness.render(160, 30);
    let place = |text: &str| {
        screen
            .find(text)
            .unwrap_or_else(|| panic!("{text} is not in\n{screen}"))
    };
    let note = place("Seek wasn't connected to the Soulseek server from 1 Jan 1970 20:20 to");
    assert!(place("before") < note && note < place("after"), "{screen}");
}

#[test]
fn private_chat_shows_conversations_and_messages() {
    let mut harness = private_chats();
    harness.key(KeyCode::F(4));
    insta::assert_snapshot!(harness.render(120, 30));
}

#[test]
fn viewing_a_conversation_clears_its_unread_badge() {
    let mut harness = private_chats();
    let chat_row = harness.tab_bar();
    assert!(chat_row.contains("Chat 3"), "{chat_row}");
    harness.key(KeyCode::F(4));
    let chat_row = harness.tab_bar();
    assert!(chat_row.contains(" 1 "), "{chat_row}");
}

#[test]
fn typing_and_enter_sends_a_private_message() {
    let mut harness = private_chats();
    harness.key(KeyCode::F(4));
    harness.key(KeyCode::Enter);
    harness.type_text("see you q");
    harness.key(KeyCode::Enter);
    assert!(!harness.app.should_quit());
    assert_eq!(
        harness.sent(),
        vec![Command::SendPrivateMessage {
            username: "erin".into(),
            text: "see you q".into()
        }]
    );
}

#[test]
fn emoji_names_are_sent_as_emoji() {
    let mut harness = private_chats();
    harness.key(KeyCode::F(4));
    harness.key(KeyCode::Enter);
    harness.type_text("at 10:30 :+1:");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::SendPrivateMessage {
            username: "erin".into(),
            text: "at 10:30 👍".into()
        }]
    );
}

#[test]
fn n_starts_a_new_conversation() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(4));
    harness.char('n');
    harness.type_text("gina");
    harness.key(KeyCode::Enter);
    harness.type_text("hello");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::SendPrivateMessage {
            username: "gina".into(),
            text: "hello".into()
        }]
    );
}

#[test]
fn empty_chat_explains_how_to_start() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(4));
    assert!(harness.screen().contains("No conversations"));
}

fn joined_room() -> Harness {
    let mut harness = Harness::logged_in();
    harness.event(Event::RoomList(vec![
        RoomSummary {
            name: "nicotine".into(),
            user_count: 120,
            private: false,
        },
        RoomSummary {
            name: "electronic".into(),
            user_count: 45,
            private: false,
        },
    ]));
    harness.key(KeyCode::F(5));
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Enter);
    harness.event(Event::RoomJoined {
        room: "electronic".into(),
        members: vec![
            member("carol", UserStatus::Online),
            member("dave", UserStatus::Away),
            member("xvilo", UserStatus::Online),
        ],
    });
    harness.event(Event::RoomMessage {
        room: "electronic".into(),
        line: line("carol", "anyone heard the new Floating Points?", 4, true),
    });
    harness.event(Event::RoomMessage {
        room: "electronic".into(),
        line: line("dave", "yes, Cascade is great", 5, true),
    });
    harness
}

#[test]
fn room_list_shows_rooms_and_enter_joins() {
    let mut harness = Harness::logged_in();
    harness.event(Event::RoomList(vec![
        RoomSummary {
            name: "nicotine".into(),
            user_count: 120,
            private: false,
        },
        RoomSummary {
            name: "electronic".into(),
            user_count: 45,
            private: false,
        },
    ]));
    harness.key(KeyCode::F(5));
    insta::assert_snapshot!(harness.render(100, 24));
    harness.key(KeyCode::Down);
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::JoinRoom("electronic".into())]);
}

#[test]
fn room_list_can_be_filtered_by_typing() {
    let mut harness = Harness::logged_in();
    harness.event(Event::RoomList(vec![
        RoomSummary {
            name: "nicotine".into(),
            user_count: 120,
            private: false,
        },
        RoomSummary {
            name: "electronic".into(),
            user_count: 45,
            private: false,
        },
    ]));
    harness.key(KeyCode::F(5));
    harness.type_text("elec");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::JoinRoom("electronic".into())]);
}

#[test]
fn joined_room_shows_messages_and_members() {
    let mut harness = joined_room();
    insta::assert_snapshot!(harness.render(160, 48));
}

#[test]
fn saying_something_in_a_room() {
    let mut harness = joined_room();
    harness.sent();
    harness.key(KeyCode::Enter);
    harness.type_text("it really is");
    harness.key(KeyCode::Enter);
    assert_eq!(
        harness.sent(),
        vec![Command::SayInRoom {
            room: "electronic".into(),
            text: "it really is".into()
        }]
    );
}

#[test]
fn l_leaves_the_selected_room() {
    let mut harness = joined_room();
    harness.sent();
    harness.char('l');
    assert_eq!(
        harness.sent(),
        vec![Command::LeaveRoom("electronic".into())]
    );
}

#[test]
fn r_refreshes_the_room_list() {
    let mut harness = joined_room();
    harness.sent();
    harness.char('r');
    assert_eq!(harness.sent(), vec![Command::RefreshRoomList]);
}

#[test]
fn j_opens_the_room_list_to_join_another_room() {
    let mut harness = joined_room();
    harness.sent();
    harness.char('j');
    harness.type_text("nico");
    harness.key(KeyCode::Enter);
    assert_eq!(harness.sent(), vec![Command::JoinRoom("nicotine".into())]);
}

#[test]
fn leaving_the_last_room_returns_to_the_room_list() {
    let mut harness = joined_room();
    harness.char('l');
    harness.event(Event::RoomLeft("electronic".into()));
    harness.sent();
    harness.type_text("nico");
    harness.key(KeyCode::Enter);
    assert!(!harness.app.should_quit());
    assert_eq!(harness.sent(), vec![Command::JoinRoom("nicotine".into())]);
}

#[test]
fn page_up_scrolls_messages_without_changing_room() {
    let mut harness = joined_room();
    harness.event(Event::RoomJoined {
        room: "ambient".into(),
        members: Vec::new(),
    });
    harness.key(KeyCode::PageUp);
    let screen = harness.render(160, 48);
    assert!(screen.contains("electronic   "), "{screen}");
}

#[test]
fn private_chat_in_a_narrow_terminal() {
    let mut harness = private_chats();
    harness.key(KeyCode::F(4));
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn room_chat_in_a_narrow_terminal() {
    let mut harness = joined_room();
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn a_message_in_another_chat_shows_in_the_notice_line_and_rings_the_bell() {
    let mut harness = private_chats();
    harness.event(Event::SettingsChanged(Box::new(
        common::with_notifications(),
    )));
    private(&mut harness, "frank", "got a minute?", 3, true);
    assert!(
        harness
            .screen()
            .contains("Message from frank: got a minute?"),
        "{}",
        harness.screen()
    );
    assert_eq!(harness.app.take_terminal_output(), ["\x07"]);
}

#[test]
fn a_message_in_the_chat_on_screen_stays_quiet_until_the_terminal_loses_focus() {
    let mut harness = private_chats();
    harness.event(Event::SettingsChanged(Box::new(
        common::with_notifications(),
    )));
    harness.key(KeyCode::F(4));
    private(&mut harness, "erin", "still there?", 3, true);
    assert_eq!(harness.app.take_terminal_output(), Vec::<String>::new());

    harness.app.set_focused(false);
    private(&mut harness, "erin", "hello?", 4, true);
    assert_eq!(harness.app.take_terminal_output(), ["\x07"]);
}
