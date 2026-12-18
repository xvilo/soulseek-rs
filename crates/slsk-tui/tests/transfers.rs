mod common;

use std::path::PathBuf;

use common::Harness;
use crossterm::event::KeyCode;
use slsk_core::api::{Command, Direction, Event, RemoteFile, Transfer, TransferId, TransferState};
use slsk_proto::types::FileAttributes;

fn transfer(
    id: u64,
    direction: Direction,
    user: &str,
    path: &str,
    done: u64,
    state: TransferState,
) -> Transfer {
    let name = path.rsplit('\\').next().unwrap();
    Transfer {
        id: TransferId(id),
        direction,
        username: user.into(),
        file: RemoteFile {
            path: path.into(),
            size: 40_000_000,
            attributes: FileAttributes::default(),
        },
        local_path: PathBuf::from(format!("/Users/me/Downloads/Seek/{user}/{name}")),
        bytes_done: done,
        state,
    }
}

fn with_transfers() -> Harness {
    let mut harness = Harness::logged_in();
    let transfers = [
        transfer(
            1,
            Direction::Download,
            "bob",
            "Music\\Discovery\\01 One More Time.flac",
            30_000_000,
            TransferState::InProgress {
                bytes_per_sec: 2_400_000,
            },
        ),
        transfer(
            2,
            Direction::Download,
            "bob",
            "Music\\Discovery\\02 Aerodynamic.flac",
            0,
            TransferState::Queued { place: Some(3) },
        ),
        transfer(
            3,
            Direction::Download,
            "carol",
            "lossless\\Cascade\\01 Birth4000.flac",
            40_000_000,
            TransferState::Completed,
        ),
        transfer(
            4,
            Direction::Download,
            "carol",
            "lossless\\Cascade\\02 Vocoder.flac",
            12_000_000,
            TransferState::Failed {
                reason: "Peer went offline".into(),
            },
        ),
        transfer(
            5,
            Direction::Download,
            "dave",
            "share\\mix.mp3",
            20_000_000,
            TransferState::Paused,
        ),
        transfer(
            6,
            Direction::Upload,
            "erin",
            "Music\\Boards of Canada\\Roygbiv.mp3",
            10_000_000,
            TransferState::InProgress {
                bytes_per_sec: 300_000,
            },
        ),
    ];
    for transfer in transfers {
        harness.event(Event::TransferUpdated(transfer));
    }
    harness.key(KeyCode::F(2));
    harness
}

#[test]
fn downloads_are_grouped_by_user_with_progress() {
    let mut harness = with_transfers();
    insta::assert_snapshot!(harness.render(160, 48));
}

#[test]
fn downloads_in_a_narrow_terminal() {
    let mut harness = with_transfers();
    insta::assert_snapshot!(harness.render(80, 24));
}

#[test]
fn tab_switches_to_uploads() {
    let mut harness = with_transfers();
    harness.key(KeyCode::Tab);
    let screen = harness.render(120, 30);
    assert!(screen.contains("Roygbiv.mp3"), "{screen}");
    assert!(!screen.contains("Aerodynamic"), "{screen}");
}

#[test]
fn empty_transfers_explain_what_goes_here() {
    let mut harness = Harness::logged_in();
    harness.key(KeyCode::F(2));
    assert!(harness.screen().contains("No downloads"));
}

#[test]
fn p_pauses_a_running_transfer_and_resumes_a_paused_one() {
    let mut harness = with_transfers();
    harness.key(KeyCode::Down);
    harness.char('p');
    assert_eq!(harness.sent(), vec![Command::PauseTransfer(TransferId(1))]);
    harness.key(KeyCode::End);
    harness.char('p');
    assert_eq!(harness.sent(), vec![Command::ResumeTransfer(TransferId(5))]);
}

#[test]
fn p_on_a_user_pauses_all_their_unfinished_transfers() {
    let mut harness = with_transfers();
    harness.char('p');
    assert_eq!(
        harness.sent(),
        vec![
            Command::PauseTransfer(TransferId(1)),
            Command::PauseTransfer(TransferId(2))
        ]
    );
}

#[test]
fn r_retries_a_failed_transfer() {
    let mut harness = with_transfers();
    for _ in 0..5 {
        harness.key(KeyCode::Down);
    }
    harness.char('r');
    assert_eq!(harness.sent(), vec![Command::RetryTransfer(TransferId(4))]);
}

#[test]
fn x_removes_and_c_clears_finished() {
    let mut harness = with_transfers();
    harness.key(KeyCode::Down);
    harness.char('x');
    harness.char('c');
    assert_eq!(
        harness.sent(),
        vec![
            Command::RemoveTransfer(TransferId(1)),
            Command::ClearFinishedTransfers
        ]
    );
}

#[test]
fn o_opens_the_containing_folder() {
    let mut harness = with_transfers();
    for _ in 0..4 {
        harness.key(KeyCode::Down);
    }
    harness.char('o');
    assert_eq!(
        harness.app.take_open_folder_requests(),
        vec![PathBuf::from("/Users/me/Downloads/Seek/carol")]
    );
}

#[test]
fn the_selection_stays_on_its_transfer_when_others_are_added() {
    let mut harness = with_transfers();
    for _ in 0..5 {
        harness.key(KeyCode::Down);
    }
    harness.event(Event::TransferUpdated(transfer(
        8,
        Direction::Download,
        "bob",
        "Music\\Discovery\\03 Digital Love.flac",
        0,
        TransferState::Queued { place: None },
    )));
    harness.render(120, 30);
    harness.char('r');
    assert_eq!(harness.sent(), vec![Command::RetryTransfer(TransferId(4))]);
}
