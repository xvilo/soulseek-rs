//! The tasks that move a transfer's bytes over a file connection. They own
//! the file and the socket, so both close when the task ends or is
//! stopped, and they report to the engine only through the inbox.

use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use slsk_proto::file::{
    decode_file_offset, decode_transfer_init, encode_file_offset, encode_transfer_init,
};
use tokio::fs::{File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout};

use super::local_path::free_name;
use super::throttle::Throttle;
use super::{TransferNews, send_news};
use crate::api::TransferId;
use crate::engine::Background;

const CHUNK: usize = 64 * 1024;

#[derive(Debug)]
pub(in crate::engine) struct Done {
    /// Where the file ended up: for a download, the final name after any
    /// " (1)" suffix.
    pub path: PathBuf,
    pub bytes_per_sec: u64,
}

#[derive(Debug)]
pub(in crate::engine) struct Failure {
    pub reason: String,
    pub bytes_done: u64,
}

fn failure(reason: impl Into<String>, bytes_done: u64) -> Failure {
    Failure {
        reason: reason.into(),
        bytes_done,
    }
}

/// Sends one transfer attempt's news to the engine.
pub(super) struct Reporter {
    inbox: mpsc::UnboundedSender<Background>,
    id: TransferId,
    attempt: u64,
}

impl Reporter {
    pub fn new(inbox: mpsc::UnboundedSender<Background>, id: TransferId, attempt: u64) -> Self {
        Self { inbox, id, attempt }
    }

    fn started(&self, bytes_done: u64) {
        send_news(
            &self.inbox,
            TransferNews::Started {
                id: self.id,
                attempt: self.attempt,
                bytes_done,
            },
        );
    }

    fn progress(&self, bytes_done: u64, bytes_per_sec: u64) {
        send_news(
            &self.inbox,
            TransferNews::Progress {
                id: self.id,
                attempt: self.attempt,
                bytes_done,
                bytes_per_sec,
            },
        );
    }

    fn finished(&self, outcome: Result<Done, Failure>) {
        send_news(
            &self.inbox,
            TransferNews::Finished {
                id: self.id,
                attempt: self.attempt,
                outcome,
            },
        );
    }
}

/// Limits shared by both directions.
pub(super) struct Timing {
    pub handshake: Duration,
    /// How long the data may stall before the attempt is given up.
    pub idle: Duration,
    pub progress_interval: Duration,
}

/// Measures speed and decides when progress is worth reporting.
struct Meter {
    started: Instant,
    first_bytes: u64,
    last_report: Instant,
    interval: Duration,
}

impl Meter {
    fn new(bytes_done: u64, interval: Duration) -> Self {
        let now = Instant::now();
        Self {
            started: now,
            first_bytes: bytes_done,
            last_report: now,
            interval,
        }
    }

    fn due(&mut self) -> bool {
        let now = Instant::now();
        let due = now.duration_since(self.last_report) >= self.interval;
        if due {
            self.last_report = now;
        }
        due
    }

    fn bytes_per_sec(&self, bytes_done: u64) -> u64 {
        let millis = self.started.elapsed().as_millis().max(1);
        let moved = u128::from(bytes_done.saturating_sub(self.first_bytes));
        u64::try_from(moved * 1000 / millis).unwrap_or(u64::MAX)
    }
}

/// The first thing an uploader sends on a file connection.
pub(super) async fn read_transfer_token(
    mut stream: TcpStream,
    limit: Duration,
) -> Result<(u32, TcpStream), String> {
    let mut token = [0; 4];
    match timeout(limit, stream.read_exact(&mut token)).await {
        Ok(Ok(_)) => Ok((decode_transfer_init(&token), stream)),
        Ok(Err(err)) => Err(err.to_string()),
        Err(_) => Err("no transfer token in time".into()),
    }
}

pub(super) struct Receive {
    pub stream: TcpStream,
    pub incomplete: PathBuf,
    pub target: PathBuf,
    pub size: u64,
    pub start_from_zero: bool,
    pub throttle: Arc<Throttle>,
    pub timing: Timing,
}

pub(super) async fn receive_file(job: Receive, reporter: Reporter) {
    let outcome = receive(job, &reporter).await;
    reporter.finished(outcome);
}

async fn receive(job: Receive, reporter: &Reporter) -> Result<Done, Failure> {
    let Receive {
        mut stream,
        incomplete,
        target,
        size,
        start_from_zero,
        throttle,
        timing,
    } = job;
    let (mut file, mut bytes_done) = open_incomplete(&incomplete, size, start_from_zero)
        .await
        .map_err(|err| failure(format!("Could not write the file: {err}"), 0))?;
    match timeout(
        timing.handshake,
        stream.write_all(&encode_file_offset(bytes_done)),
    )
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(err)) => return Err(failure(format!("Lost the connection: {err}"), bytes_done)),
        Err(_) => return Err(failure("The uploader stopped reading", bytes_done)),
    }
    reporter.started(bytes_done);

    let mut meter = Meter::new(bytes_done, timing.progress_interval);
    let mut buffer = vec![0; CHUNK];
    while bytes_done < size {
        let wanted = usize::try_from(size - bytes_done).map_or(CHUNK, |left| left.min(CHUNK));
        let read = match timeout(timing.idle, stream.read(&mut buffer[..wanted])).await {
            Ok(Ok(0)) => {
                return Err(failure(
                    "The uploader closed the connection early",
                    bytes_done,
                ));
            }
            Ok(Ok(read)) => read,
            Ok(Err(err)) => return Err(failure(format!("Lost the connection: {err}"), bytes_done)),
            Err(_) => return Err(failure("The upload stalled", bytes_done)),
        };
        file.write_all(&buffer[..read])
            .await
            .map_err(|err| failure(format!("Could not write the file: {err}"), bytes_done))?;
        bytes_done += read as u64;
        throttle.take(read as u64).await;
        if meter.due() {
            reporter.progress(bytes_done, meter.bytes_per_sec(bytes_done));
        }
    }
    file.flush()
        .await
        .map_err(|err| failure(format!("Could not write the file: {err}"), bytes_done))?;
    drop(file);
    drop(stream);

    let path = move_into_place(incomplete, target).await.map_err(|err| {
        failure(
            format!("Could not move the finished file: {err}"),
            bytes_done,
        )
    })?;
    Ok(Done {
        path,
        bytes_per_sec: meter.bytes_per_sec(bytes_done),
    })
}

/// Opens the partial file and returns it with the length to resume from.
/// A file longer than the transfer can't be a prefix of it, so it starts
/// over like one that must.
async fn open_incomplete(
    path: &Path,
    size: u64,
    start_from_zero: bool,
) -> std::io::Result<(File, u64)> {
    if let Some(folder) = path.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .await?;
    let mut length = file.metadata().await?.len();
    if start_from_zero || length > size {
        file.set_len(0).await?;
        length = 0;
    }
    file.seek(SeekFrom::Start(length)).await?;
    Ok((file, length))
}

async fn move_into_place(incomplete: PathBuf, target: PathBuf) -> std::io::Result<PathBuf> {
    tokio::task::spawn_blocking(move || {
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let target = free_name(&target, Path::exists);
        if std::fs::rename(&incomplete, &target).is_err() {
            // Renaming fails across volumes, e.g. downloads on an external
            // disk.
            write_into_place(std::fs::File::open(&incomplete)?, &target)?;
            std::fs::remove_file(&incomplete)?;
        }
        Ok(target)
    })
    .await
    .map_err(std::io::Error::other)?
}

/// Writes through a temporary file beside `target`, so a copy that fails
/// part way, e.g. on a full disk, leaves no truncated file under the final
/// name.
fn write_into_place(data: impl std::io::Read, target: &Path) -> std::io::Result<()> {
    let temporary = temporary_path_beside(target);
    let written = write_then_rename(data, &temporary, target);
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

fn write_then_rename(
    mut data: impl std::io::Read,
    temporary: &Path,
    target: &Path,
) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    std::io::copy(&mut data, &mut file)?;
    file.sync_all()?;
    std::fs::rename(temporary, target)
}

/// Short, so it fits however long the target's name is, and hidden.
fn temporary_path_beside(target: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    target.with_file_name(format!(".seek-moving-{}-{number}", std::process::id()))
}

pub(super) struct Send {
    pub stream: TcpStream,
    pub token: u32,
    pub path: PathBuf,
    pub size: u64,
    pub throttle: Arc<Throttle>,
    pub timing: Timing,
}

pub(super) async fn send_file(job: Send, reporter: Reporter) {
    let outcome = send(job, &reporter).await;
    reporter.finished(outcome);
}

async fn send(job: Send, reporter: &Reporter) -> Result<Done, Failure> {
    let Send {
        mut stream,
        token,
        path,
        size,
        throttle,
        timing,
    } = job;
    let handshake = async {
        stream.write_all(&encode_transfer_init(token)).await?;
        let mut offset = [0; 8];
        stream.read_exact(&mut offset).await?;
        Ok::<u64, std::io::Error>(decode_file_offset(&offset))
    };
    let offset = match timeout(timing.handshake, handshake).await {
        Ok(Ok(offset)) => offset,
        Ok(Err(err)) => return Err(failure(format!("Lost the connection: {err}"), 0)),
        Err(_) => return Err(failure("The downloader did not send an offset", 0)),
    };
    if offset > size {
        return Err(failure("The downloader asked to start past the end", 0));
    }
    let mut file = File::open(&path)
        .await
        .map_err(|err| failure(format!("Could not read the file: {err}"), offset))?;
    file.seek(SeekFrom::Start(offset))
        .await
        .map_err(|err| failure(format!("Could not read the file: {err}"), offset))?;
    reporter.started(offset);

    let mut bytes_done = offset;
    let mut meter = Meter::new(offset, timing.progress_interval);
    let mut buffer = vec![0; CHUNK];
    while bytes_done < size {
        let wanted = usize::try_from(size - bytes_done).map_or(CHUNK, |left| left.min(CHUNK));
        let read = file
            .read(&mut buffer[..wanted])
            .await
            .map_err(|err| failure(format!("Could not read the file: {err}"), bytes_done))?;
        if read == 0 {
            return Err(failure(
                "The file got shorter while it was sent",
                bytes_done,
            ));
        }
        throttle.take(read as u64).await;
        match timeout(timing.idle, stream.write_all(&buffer[..read])).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(failure(format!("Lost the connection: {err}"), bytes_done)),
            Err(_) => return Err(failure("The downloader stopped reading", bytes_done)),
        }
        bytes_done += read as u64;
        if meter.due() {
            reporter.progress(bytes_done, meter.bytes_per_sec(bytes_done));
        }
    }
    drop(file);
    // The downloader closes the connection once it has everything; closing
    // first could throw away data still in flight.
    let mut rest = [0; 64];
    let _ = timeout(timing.handshake, async {
        while matches!(stream.read(&mut rest).await, Ok(read) if read > 0) {}
    })
    .await;
    Ok(Done {
        path,
        bytes_per_sec: meter.bytes_per_sec(bytes_done),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// Gives some bytes, then fails like a disk that filled up.
    struct FailsPartWay {
        given: bool,
    }

    impl Read for FailsPartWay {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if std::mem::replace(&mut self.given, true) {
                return Err(std::io::Error::other("No space left on device"));
            }
            buf[..100].fill(7);
            Ok(100)
        }
    }

    fn entries(folder: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("song.mp3");

        let copied = write_into_place(FailsPartWay { given: false }, &target);

        assert!(copied.is_err());
        assert_eq!(entries(folder.path()), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_copy_lands_under_the_final_name() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("song.mp3");

        write_into_place(&b"music"[..], &target).unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), b"music");
        assert_eq!(entries(folder.path()), vec![target]);
    }
}
