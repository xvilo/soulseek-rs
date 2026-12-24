//! The requests Lidarr sends, against a real `seekd` with a fake server and
//! a fake uploader.

mod support;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use serde_json::Value;
use slsk_config::paths::Paths;
use slsk_config::settings::{Settings, SettingsFiles};
use slsk_core::api::{Command, SearchId};
use slsk_core::{EngineConfig, PortMappingMode};
use slsk_daemon::{Options, Running};
use slsk_proto::file::encode_transfer_init;
use slsk_proto::peer::{PeerMessage, TransferReply};
use slsk_proto::server::ToServer;
use slsk_proto::types::{ConnectionType, FileAttributes, FileEntry, TransferDirection};
use support::fake_peer::{FakePeer, PeerStream};
use support::fake_server::FakeServer;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const KEY: &str = "a-key-only-for-lidarr";
const MUSIC: &str = "/lidarr/newznab/api?t=music&cat=3000,3010,3030,3040&extended=1&apikey=a-key-only-for-lidarr&offset=0&limit=100";
const SABNZBD: &str = "/lidarr/sabnzbd/api?apikey=a-key-only-for-lidarr&output=json&mode=";
const SONG: &str = "Music\\Simon & Garfunkel\\Bookends <1968>\\01 Bookends.flac";

struct Setup {
    server: FakeServer,
    daemon: Running,
    listen_port: u16,
    downloads: PathBuf,
    root: TempDir,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn daemon(key: Option<&str>, log_in: bool) -> Setup {
    let mut server = FakeServer::start().await;
    let root = tempfile::tempdir().unwrap();
    let paths = Paths::under(root.path());
    paths.ensure_dirs().unwrap();
    let listen_port = free_port();
    let mut settings = Settings::default_for(&paths);
    settings.network.server_host = "127.0.0.1".into();
    settings.network.server_port = server.port;
    settings.network.listen_port = listen_port;
    settings.save(&paths).unwrap();
    Setup {
        daemon: start(&root, &mut server, key, log_in).await,
        server,
        listen_port,
        downloads: root.path().join("dl"),
        root,
    }
}

async fn start(
    root: &TempDir,
    server: &mut FakeServer,
    key: Option<&str>,
    log_in: bool,
) -> Running {
    let downloads = root.path().join("dl");
    let mut args = vec![
        "seekd",
        "--data-dir",
        root.path().to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
        "--downloads-dir",
        downloads.to_str().unwrap(),
        "--lidarr-search-seconds",
        "1",
    ];
    if log_in {
        args.extend(["--username", "me", "--password", "pw"]);
    }
    if let Some(key) = key {
        args.extend(["--lidarr-api-key", key]);
    }
    let options = Options::try_parse_from(args).unwrap();
    let config = EngineConfig {
        listen_ip: Ipv4Addr::LOCALHOST,
        port_mapping: PortMappingMode::Disabled,
        port_checker: None,
        ..EngineConfig::default()
    };
    let daemon = slsk_daemon::start(&options, config).await.unwrap();
    if log_in {
        server.accept_login("welcome").await;
        while daemon.status().logged_in_as.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    daemon
}

struct Answer {
    status: u16,
    head: String,
    body: String,
}

async fn request(addr: SocketAddr, head: String, body: &[u8]) -> Answer {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    Answer {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head: head.to_lowercase(),
        body: body.to_owned(),
    }
}

async fn get(addr: SocketAddr, path: &str) -> Answer {
    request(addr, format!("GET {path} HTTP/1.0\r\n\r\n"), b"").await
}

async fn sabnzbd(addr: SocketAddr, mode: &str) -> Value {
    let answer = get(addr, &format!("{SABNZBD}{mode}")).await;
    assert_eq!(answer.status, 200);
    serde_json::from_str(&answer.body).unwrap()
}

async fn add_nzb(addr: SocketAddr, nzb: &str) -> Value {
    let body = format!(
        "--xyz\r\nContent-Disposition: form-data; name=\"name\"; filename=\"a.nzb\"\r\n\
         Content-Type: application/x-nzb\r\n\r\n{nzb}\r\n--xyz--\r\n"
    );
    let head = format!(
        "POST {SABNZBD}addfile&cat=music&priority=-100 HTTP/1.0\r\n\
         Content-Type: multipart/form-data; boundary=xyz\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    serde_json::from_str(&request(addr, head, body.as_bytes()).await.body).unwrap()
}

/// Titles and enclosure links in a feed. It's parsed like Lidarr does, so
/// one that isn't valid XML fails here.
fn items(feed: &str) -> Vec<(String, String)> {
    let feed = roxmltree::Document::parse(feed).unwrap();
    feed.descendants()
        .filter(|node| node.has_tag_name("item"))
        .map(|item| {
            let child = |name| {
                item.children()
                    .find(|node| node.has_tag_name(name))
                    .unwrap()
            };
            (
                child("title").text().unwrap().to_owned(),
                child("enclosure").attribute("url").unwrap().to_owned(),
            )
        })
        .collect()
}

fn error_code(answer: &Answer) -> Option<String> {
    let body = roxmltree::Document::parse(&answer.body).unwrap();
    body.root_element().attribute("code").map(str::to_owned)
}

#[tokio::test]
async fn without_a_key_there_is_nothing_for_lidarr() {
    let setup = daemon(None, false).await;
    for path in [
        "/lidarr/newznab/api?t=caps",
        "/lidarr/sabnzbd/api?mode=version",
    ] {
        assert_eq!(get(setup.daemon.addr, path).await.status, 404, "{path}");
    }
}

#[tokio::test]
async fn lidarrs_connection_tests_pass_and_a_wrong_key_is_explained() {
    let setup = daemon(Some(KEY), true).await;
    let addr = setup.daemon.addr;

    let caps = get(addr, &format!("/lidarr/newznab/api?t=caps&apikey={KEY}")).await;
    let caps = roxmltree::Document::parse(&caps.body).unwrap();
    let search = caps
        .descendants()
        .find(|node| node.has_tag_name("audio-search"))
        .unwrap();
    assert_eq!(search.attribute("supportedParams"), Some("q,artist,album"));
    assert_eq!(search.attribute("searchEngine"), Some("raw"));

    assert_eq!(items(&get(addr, MUSIC).await.body).len(), 1);
    let artist_only = get(addr, &format!("{MUSIC}&q=&artist=Air")).await;
    assert_eq!(items(&artist_only.body), []);
    let second_page = MUSIC.replace("offset=0", "offset=100");
    let second_page = get(addr, &format!("{second_page}&q=&artist=Air&album=Moon")).await;
    assert_eq!(items(&second_page.body), []);

    for key in ["wrong", &setup.daemon.token] {
        let wrong = get(addr, &format!("/lidarr/newznab/api?t=caps&apikey={key}")).await;
        assert_eq!(error_code(&wrong).as_deref(), Some("100"));
        let wrong = get(
            addr,
            &format!("/lidarr/sabnzbd/api?mode=queue&apikey={key}"),
        )
        .await;
        let wrong: Value = serde_json::from_str(&wrong.body).unwrap();
        assert_eq!(wrong["status"], false);
        assert_eq!(wrong["error"], "API Key Incorrect");
    }

    let version = get(addr, "/lidarr/sabnzbd/api?mode=version").await;
    let version: Value = serde_json::from_str(&version.body).unwrap();
    assert!(version["version"].as_str().unwrap().starts_with("4."));
    let config = sabnzbd(addr, "get_config").await;
    assert_eq!(
        config["config"]["misc"]["complete_dir"],
        setup.downloads.to_str().unwrap()
    );
    let music = &config["config"]["categories"][1];
    assert_eq!(
        (&music["name"], &music["dir"]),
        (&"music".into(), &"lidarr".into())
    );
    assert!(setup.downloads.join("lidarr").is_dir());
    let refused = add_nzb(addr, "<nzb><file/></nzb>").await;
    assert_eq!(refused["status"], false);

    let api = get(addr, &format!("/api/auth?apikey={KEY}")).await;
    assert_eq!(api.status, 401, "the key opens nothing else");
}

#[tokio::test]
async fn a_logged_out_seekd_is_an_error_not_an_empty_answer() {
    let setup = daemon(Some(KEY), false).await;
    let answer = get(setup.daemon.addr, MUSIC).await;
    assert_eq!(error_code(&answer).as_deref(), Some("900"));
}

#[tokio::test]
async fn too_many_searches_make_lidarr_wait() {
    let setup = daemon(Some(KEY), true).await;
    for number in 0..30 {
        setup.daemon.hub().send(Command::Search {
            id: SearchId(number),
            query: "x".into(),
        });
    }
    let answer = get(
        setup.daemon.addr,
        &format!("{MUSIC}&q=&artist=Air&album=Moon"),
    )
    .await;
    assert_eq!(answer.status, 429);
    let seconds = answer.head.split_once("retry-after: ").unwrap().1;
    let seconds: u64 = seconds.lines().next().unwrap().parse().unwrap();
    assert!((200..=221).contains(&seconds), "{seconds}");
}

/// Finds one song at bob's and has Lidarr grab it. Returns the job's id and
/// bob's connection.
async fn grab(setup: &mut Setup, size: u64) -> (String, PeerStream) {
    let addr = setup.daemon.addr;
    let search = format!("{MUSIC}&q=&artist=Simon%20%26%20Garfunkel&album=Bookends");
    let search = tokio::spawn(async move { get(addr, &search).await });
    let token = setup
        .server
        .expect(|message| match message {
            ToServer::FileSearch { token, query } => {
                assert_eq!(query, "Simon Garfunkel Bookends");
                Some(*token)
            }
            _ => None,
        })
        .await;
    let mut bob = PeerStream::connect_as(setup.listen_port, "bob", ConnectionType::Peer).await;
    bob.send(PeerMessage::SearchResponse {
        username: "bob".into(),
        token,
        results: vec![FileEntry {
            name: SONG.into(),
            size,
            attributes: FileAttributes::default(),
        }],
        slot_free: true,
        avg_speed: 500,
        queue_length: 0,
        private_results: Vec::new(),
    })
    .await;

    let found = items(&search.await.unwrap().body);
    assert_eq!(found.len(), 1);
    let (title, link) = &found[0];
    assert_eq!(title, "Simon & Garfunkel - Bookends (1968) [FLAC]");
    let gone = get(addr, &link.replace("id=", "id=x")).await;
    assert_eq!(gone.status, 404);
    let nzb = get(addr, link).await;
    assert_eq!(nzb.status, 200);
    let added = add_nzb(addr, &nzb.body).await;
    assert_eq!(added["status"], true);
    let id = added["nzo_ids"][0].as_str().unwrap().to_owned();
    assert_eq!(
        bob.recv().await,
        PeerMessage::QueueUpload {
            filename: SONG.into()
        }
    );
    (id, bob)
}

/// Bob offers the song, and sends it once `seekd` accepts.
async fn send_song(bob: &mut PeerStream, listen_port: u16) {
    bob.send(PeerMessage::TransferRequest {
        direction: TransferDirection::Upload,
        token: 7,
        filename: SONG.into(),
        size: Some(5),
    })
    .await;
    assert_eq!(
        bob.recv().await,
        PeerMessage::TransferResponse {
            token: 7,
            reply: TransferReply::Allowed { size: None },
        }
    );
    let mut file = PeerStream::connect_as(listen_port, "bob", ConnectionType::File).await;
    file.send_raw(&encode_transfer_init(7)).await;
    file.recv_raw(8).await;
    file.send_raw(b"music").await;
    file.expect_closed().await;
}

async fn first_in_history(addr: SocketAddr) -> Value {
    for _ in 0..500 {
        let history = sabnzbd(addr, "history&start=0&limit=60&category=music").await;
        if let Some(slot) = history["history"]["slots"].get(0) {
            return slot.clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing in the history");
}

#[tokio::test]
async fn an_album_is_found_downloaded_and_cleaned_up() {
    let mut setup = daemon(Some(KEY), true).await;
    let addr = setup.daemon.addr;
    let (id, mut bob) = grab(&mut setup, 5).await;

    let queue = sabnzbd(addr, "queue&start=0&limit=0&category=music").await;
    let slot = &queue["queue"]["slots"][0];
    assert_eq!(slot["nzo_id"], *id);
    assert_eq!(slot["status"], "Queued");
    assert_eq!(slot["cat"], "music");

    send_song(&mut bob, setup.listen_port).await;

    let done = first_in_history(addr).await;
    assert_eq!(done["status"], "Completed");
    assert_eq!(done["nzo_id"], *id);
    let folder = PathBuf::from(done["storage"].as_str().unwrap());
    assert_eq!(folder.parent().unwrap(), setup.downloads.join("lidarr"));
    let song = folder.join("01 Bookends.flac");
    assert_eq!(std::fs::read(&song).unwrap(), b"music");

    let delete = format!("history&name=delete&del_files=1&value={id}&archive=1");
    assert_eq!(sabnzbd(addr, &delete).await["status"], true);
    assert!(!folder.exists());
    let history = sabnzbd(addr, "history").await;
    assert_eq!(history["history"]["slots"], serde_json::json!([]));
}

#[tokio::test]
async fn a_refused_upload_fails_the_download() {
    let mut setup = daemon(Some(KEY), true).await;
    let (_, mut bob) = grab(&mut setup, 5).await;
    bob.send(PeerMessage::UploadDenied {
        filename: SONG.into(),
        reason: "File not shared.".into(),
    })
    .await;
    let failed = first_in_history(setup.daemon.addr).await;
    assert_eq!(failed["status"], "Failed");
    assert_eq!(failed["fail_message"], "01 Bookends.flac: File not shared.");
}

#[tokio::test]
async fn a_restart_halfway_still_ends_in_a_finished_album() {
    let mut setup = daemon(Some(KEY), true).await;
    let (id, _bob) = grab(&mut setup, 5).await;
    setup.daemon.stop().await;

    let daemon = start(&setup.root, &mut setup.server, Some(KEY), true).await;
    let peer = FakePeer::listen().await;
    setup.server.answer_peer_address("bob", peer.port).await;
    let mut bob = peer.accept().await;
    bob.recv_init().await;
    assert_eq!(
        bob.recv().await,
        PeerMessage::QueueUpload {
            filename: SONG.into()
        }
    );
    send_song(&mut bob, setup.listen_port).await;
    let done = first_in_history(daemon.addr).await;
    assert_eq!(done["status"], "Completed");
    assert_eq!(done["nzo_id"], *id);
    let folder = PathBuf::from(done["storage"].as_str().unwrap());
    assert_eq!(
        std::fs::read(folder.join("01 Bookends.flac")).unwrap(),
        b"music"
    );
}
