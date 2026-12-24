//! The albums Lidarr asked for. A job is a list of files and the folder they
//! go to; its state follows from the engine's transfers into that folder.
//! Jobs are kept in a file, so they outlive a restart like the download
//! queue does.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use slsk_core::api::{
    Command, ConnectionState, Direction, Event, Transfer, TransferId, TransferState,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use super::matching::ReleaseFile;
use super::nzb::Nzb;
use crate::hub::Hub;
use crate::private_file;

/// The folder below the downloads folder that holds a folder per job.
pub const FOLDER: &str = "lidarr";
const FILE: &str = "lidarr.json";

/// A download that got nothing for this long won't come: the user went
/// offline, or their queue doesn't move.
const STALL_LIMIT: Duration = Duration::from_hours(2);
const STALL_CHECK: Duration = Duration::from_secs(60);

/// Leaves room for the job's id within the 255 bytes a file name may have.
const MAX_TITLE_BYTES: usize = 180;

/// A copy into the downloads folder that was under way when its transfer was
/// cancelled still finishes. This is how long it gets before the job's folder
/// is cleaned a second time.
const LATE_FILES: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_mins(2)
};

pub struct Jobs {
    path: PathBuf,
    all: Mutex<Vec<Job>>,
    /// Held while writing the file.
    writing: Mutex<()>,
}

/// What following an event leads to.
#[derive(Debug, Default)]
struct Step {
    /// The jobs have to be saved.
    changed: bool,
    commands: Vec<Command>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Job {
    id: String,
    title: String,
    username: String,
    category: String,
    /// Below [`FOLDER`]. Ends in the id, so no other download writes there.
    folder: String,
    files: Vec<JobFile>,
    failed: Option<String>,
    #[serde(skip, default = "Instant::now")]
    last_data: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JobFile {
    #[serde(flatten)]
    wanted: ReleaseFile,
    /// Where it is on disk once it's complete.
    saved: Option<PathBuf>,
    #[serde(skip)]
    transfer: Option<TransferId>,
    /// Where the transfer will put it.
    #[serde(skip)]
    target: Option<PathBuf>,
    #[serde(skip)]
    paused: bool,
    #[serde(skip)]
    bytes_done: u64,
    #[serde(skip)]
    bytes_per_sec: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Queued,
    Downloading { bytes_per_sec: u64 },
    Completed,
    Failed(String),
}

/// What the download client tells Lidarr about a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobView {
    pub id: String,
    pub title: String,
    pub category: String,
    pub state: State,
    pub size: u64,
    pub bytes_left: u64,
    /// The job's own folder, once a file is in it.
    pub folder: Option<PathBuf>,
}

impl JobFile {
    fn new(wanted: ReleaseFile) -> Self {
        Self {
            wanted,
            saved: None,
            transfer: None,
            target: None,
            paused: false,
            bytes_done: 0,
            bytes_per_sec: 0,
        }
    }
}

impl Job {
    fn new(nzb: Nzb, category: String) -> Self {
        let id = format!("seek-{:016x}", rand::random::<u64>());
        Self {
            folder: folder_name(&nzb.title, &id),
            id,
            title: nzb.title,
            username: nzb.username,
            category,
            files: nzb.files.into_iter().map(JobFile::new).collect(),
            failed: None,
            last_data: Instant::now(),
        }
    }

    fn is_active(&self) -> bool {
        self.failed.is_none() && self.files.iter().any(|file| file.saved.is_none())
    }

    fn owns(&self, transfer: &Transfer) -> bool {
        transfer.direction == Direction::Download
            && transfer.username == self.username
            && self.folder_of(&transfer.local_path).is_some()
    }

    /// The job's own folder, when `path` is inside it.
    fn folder_of<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.ancestors().skip(1).find(|folder| {
            folder.file_name().is_some_and(|name| name == &*self.folder)
                && folder
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == FOLDER)
        })
    }

    /// Asks for the files that aren't there and that no transfer is for.
    fn missing(&self) -> Vec<Command> {
        self.files
            .iter()
            .filter(|file| file.saved.is_none() && file.transfer.is_none())
            .map(|file| {
                let mut folders = vec![FOLDER.to_owned(), self.folder.clone()];
                folders.extend(file.wanted.disc.map(|disc| format!("CD{disc}")));
                Command::DownloadInto {
                    username: self.username.clone(),
                    file: file.wanted.file.clone(),
                    folders,
                }
            })
            .collect()
    }

    /// Marks the job failed and says how to cancel the rest of it.
    fn fail(&mut self, reason: String, because_of: Option<TransferId>) -> Vec<Command> {
        tracing::info!(title = %self.title, %reason, "a download for Lidarr failed");
        self.failed = Some(reason);
        self.files
            .iter()
            .filter(|file| file.saved.is_none())
            .filter_map(|file| file.transfer)
            .filter(|&id| Some(id) != because_of)
            .map(Command::RemoveTransfer)
            .collect()
    }

    /// Takes over what a transfer says about one of the files.
    fn update(&mut self, transfer: &Transfer, now: Instant) -> Step {
        let was_active = self.is_active();
        let Some(file) = self
            .files
            .iter_mut()
            .find(|file| file.wanted.file.path == transfer.file.path)
        else {
            return Step::default();
        };
        if transfer.bytes_done > file.bytes_done {
            self.last_data = now;
        }
        file.transfer = Some(transfer.id);
        file.target = Some(transfer.local_path.clone());
        file.paused = transfer.state == TransferState::Paused;
        file.bytes_done = transfer.bytes_done;
        file.bytes_per_sec = match transfer.state {
            TransferState::InProgress { bytes_per_sec } => bytes_per_sec,
            _ => 0,
        };
        match &transfer.state {
            TransferState::Completed => {
                let changed = file.saved.as_ref() != Some(&transfer.local_path);
                file.saved = Some(transfer.local_path.clone());
                self.last_data = now;
                if was_active && !self.is_active() {
                    tracing::info!(title = %self.title, "a download for Lidarr is complete");
                }
                Step {
                    changed,
                    commands: Vec::new(),
                }
            }
            TransferState::Failed { reason } if was_active => {
                let reason = format!("{}: {reason}", transfer.file.file_name());
                Step {
                    changed: true,
                    commands: self.fail(reason, Some(transfer.id)),
                }
            }
            _ => Step::default(),
        }
    }

    fn view(&self) -> JobView {
        let size = |file: &JobFile| file.wanted.file.size;
        let bytes_per_sec = self.files.iter().map(|file| file.bytes_per_sec).sum();
        let state = match &self.failed {
            Some(reason) => State::Failed(reason.clone()),
            None if !self.is_active() => State::Completed,
            None if bytes_per_sec > 0 => State::Downloading { bytes_per_sec },
            None => State::Queued,
        };
        JobView {
            id: self.id.clone(),
            title: self.title.clone(),
            category: self.category.clone(),
            state,
            size: self.files.iter().map(size).sum(),
            bytes_left: self
                .files
                .iter()
                .filter(|file| file.saved.is_none())
                .map(|file| size(file).saturating_sub(file.bytes_done))
                .sum(),
            folder: self
                .files
                .iter()
                .find_map(|file| self.folder_of(file.saved.as_ref()?))
                .map(Path::to_path_buf),
        }
    }

    /// Deletes the files the job wrote when asked to, and in any case the
    /// folders that are empty then.
    fn clean_up(&self, delete_files: bool) {
        for path in self
            .files
            .iter()
            .filter_map(|file| file.saved.as_ref().or(file.target.as_ref()))
        {
            let Some(folder) = self.folder_of(path) else {
                continue;
            };
            if delete_files
                && let Err(err) = std::fs::remove_file(path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %path.display(), %err, "could not delete a file Lidarr is done with");
            }
            for folder in path
                .ancestors()
                .skip(1)
                .take_while(|at| at.starts_with(folder))
            {
                let _ = std::fs::remove_dir(folder);
            }
        }
    }
}

/// `title` as a folder name every system accepts, network shares included,
/// followed by the id. The engine must have nothing left to clean in it, or
/// the job wouldn't recognise its own folder.
fn folder_name(title: &str, id: &str) -> String {
    let mut clean: String = title
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let mut end = clean.len().min(MAX_TITLE_BYTES);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    clean.truncate(end);
    let clean = clean.trim().trim_start_matches('.').trim_start();
    if clean.is_empty() {
        id.to_owned()
    } else {
        format!("{clean} {id}")
    }
}

impl Jobs {
    /// Reads the jobs back. A file seekd can't read is set aside rather than
    /// overwritten.
    pub fn open(data_dir: &Path) -> Arc<Self> {
        let path = data_dir.join(FILE);
        let read = std::fs::read(&path)
            .and_then(|bytes| serde_json::from_slice(&bytes).map_err(std::io::Error::other));
        let jobs = read.unwrap_or_else(|err| {
            if err.kind() != std::io::ErrorKind::NotFound {
                let aside = path.with_extension("json.unreadable");
                tracing::warn!(
                    "could not read {}, so Lidarr's downloads are forgotten; it's kept as {}: {err}",
                    path.display(),
                    aside.display()
                );
                let _ = std::fs::rename(&path, aside);
            }
            Vec::new()
        });
        Arc::new(Self {
            path,
            all: Mutex::new(jobs),
            writing: Mutex::default(),
        })
    }

    fn jobs(&self) -> MutexGuard<'_, Vec<Job>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes the jobs as they are once it's this call's turn, so the last
    /// one to write always writes the latest.
    fn write(&self) -> std::io::Result<()> {
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = serde_json::to_vec_pretty(&*self.jobs()).expect("jobs always encode");
        private_file::replace(&self.path, &bytes)
    }

    async fn save(self: &Arc<Self>) -> std::io::Result<()> {
        let jobs = self.clone();
        let saved = tokio::task::spawn_blocking(move || jobs.write())
            .await
            .map_err(std::io::Error::other)
            .flatten();
        if let Err(err) = &saved {
            tracing::warn!("could not write {}: {err}", self.path.display());
        }
        saved
    }

    /// Starts a job and returns its id. Fails when the job can't be saved,
    /// since a restart would forget it.
    pub async fn add(
        self: &Arc<Self>,
        hub: &Hub,
        nzb: Nzb,
        category: String,
    ) -> std::io::Result<String> {
        let mut job = Job::new(nzb, category);
        // The engine downloads a file once at a time, so one that's already
        // on its way would never arrive in this job's folder.
        let taken = hub.read_state(|state| {
            state.transfers.values().any(|transfer| {
                transfer.direction == Direction::Download
                    && !transfer.state.is_finished()
                    && transfer.username == job.username
                    && job
                        .files
                        .iter()
                        .any(|file| file.wanted.file.path == transfer.file.path)
            })
        });
        let commands = if taken {
            job.fail("Seek is already downloading these files".into(), None)
        } else {
            tracing::info!(title = %job.title, username = %job.username, "downloading for Lidarr");
            job.missing()
        };
        let id = job.id.clone();
        self.jobs().push(job);
        if let Err(err) = self.save().await {
            self.jobs().retain(|job| job.id != id);
            return Err(err);
        }
        for command in commands {
            hub.send(command);
        }
        Ok(id)
    }

    /// Forgets a job, cancels what's left of it and takes its downloads off
    /// Seek's list. `false` when there's no such job.
    pub async fn remove(self: &Arc<Self>, hub: &Hub, id: &str, delete_files: bool) -> bool {
        let job = {
            let mut jobs = self.jobs();
            let Some(at) = jobs.iter().position(|job| job.id == id) else {
                return false;
            };
            Arc::new(jobs.remove(at))
        };
        let _ = self.save().await;
        for transfer in job.files.iter().filter_map(|file| file.transfer) {
            hub.send(Command::RemoveTransfer(transfer));
        }
        let clean_up =
            move |job: Arc<Job>| tokio::task::spawn_blocking(move || job.clean_up(delete_files));
        let _ = clean_up(job.clone()).await;
        if delete_files && job.files.iter().any(|file| file.saved.is_none()) {
            tokio::spawn(async move {
                tokio::time::sleep(LATE_FILES).await;
                let _ = clean_up(job).await;
            });
        }
        true
    }

    /// Oldest first.
    pub fn list(&self) -> Vec<JobView> {
        self.jobs().iter().map(Job::view).collect()
    }

    /// Follows the engine until it stops. `events` must have been subscribed
    /// to before the engine's first event, which report the downloads it
    /// kept from the last run.
    pub async fn run(self: Arc<Self>, hub: Arc<Hub>, mut events: broadcast::Receiver<Arc<Event>>) {
        let mut check = tokio::time::interval(STALL_CHECK);
        loop {
            let step = tokio::select! {
                event = events.recv() => match event {
                    Ok(event) => self.follow(&event, Instant::now()),
                    Err(RecvError::Lagged(_)) => self.catch_up(&hub, Instant::now()),
                    Err(RecvError::Closed) => return,
                },
                _ = check.tick() => {
                    let logged_in = hub.status().logged_in_as.is_some();
                    self.fail_stalled(logged_in, Instant::now())
                }
            };
            for command in step.commands {
                hub.send(command);
            }
            if step.changed {
                let _ = self.save().await;
            }
        }
    }

    fn follow(&self, event: &Event, now: Instant) -> Step {
        match event {
            Event::TransferUpdated(transfer) => self
                .jobs()
                .iter_mut()
                .find(|job| job.owns(transfer))
                .map_or_default(|job| job.update(transfer, now)),
            Event::TransferRemoved(id) => self.removed(*id),
            // By now the engine has reported every download it kept, so one
            // that's missing was lost and has to be asked for again.
            Event::Connection(ConnectionState::LoggedIn { .. }) => Step {
                changed: false,
                commands: self
                    .jobs()
                    .iter_mut()
                    .filter(|job| job.is_active())
                    .flat_map(|job| {
                        job.last_data = now;
                        job.missing()
                    })
                    .collect(),
            },
            _ => Step::default(),
        }
    }

    fn removed(&self, id: TransferId) -> Step {
        let mut jobs = self.jobs();
        let Some((job, at)) = jobs.iter_mut().find_map(|job| {
            let at = job
                .files
                .iter()
                .position(|file| file.transfer == Some(id))?;
            Some((job, at))
        }) else {
            return Step::default();
        };
        let was_active = job.is_active();
        let file = &mut job.files[at];
        file.transfer = None;
        file.paused = false;
        file.bytes_per_sec = 0;
        if !was_active || file.saved.is_some() {
            return Step::default();
        }
        let reason = format!("{} was removed in Seek", file.wanted.file.file_name());
        Step {
            changed: true,
            commands: job.fail(reason, None),
        }
    }

    /// After missing events, goes by the transfers as they are now.
    fn catch_up(&self, hub: &Hub, now: Instant) -> Step {
        let transfers = hub.read_state(|state| state.transfers.clone());
        let gone: Vec<TransferId> = self
            .jobs()
            .iter()
            .flat_map(|job| &job.files)
            .filter_map(|file| file.transfer)
            .filter(|id| !transfers.contains_key(id))
            .collect();
        transfers
            .into_values()
            .map(|transfer| self.follow(&Event::TransferUpdated(transfer), now))
            .chain(gone.into_iter().map(|id| self.removed(id)))
            .fold(Step::default(), |mut all, step| {
                all.changed |= step.changed;
                all.commands.extend(step.commands);
                all
            })
    }

    /// The clock stands still while seekd isn't logged in or a file is
    /// paused: that nothing arrives then isn't the uploader's fault.
    fn fail_stalled(&self, logged_in: bool, now: Instant) -> Step {
        let mut step = Step::default();
        for job in self.jobs().iter_mut().filter(|job| job.is_active()) {
            if !logged_in || job.files.iter().any(|file| file.paused) {
                job.last_data = now;
            } else if now.duration_since(job.last_data) >= STALL_LIMIT {
                step.commands
                    .extend(job.fail("Nothing arrived for 2 hours".into(), None));
                step.changed = true;
            }
        }
        step
    }
}

#[cfg(test)]
mod tests {
    use slsk_core::api::{FileAttributes, RemoteFile};
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;

    struct Setup {
        hub: Arc<Hub>,
        commands: UnboundedReceiver<Command>,
        jobs: Arc<Jobs>,
        root: tempfile::TempDir,
    }

    fn setup() -> Setup {
        let detached = slsk_core::Client::detached();
        let root = tempfile::tempdir().unwrap();
        Setup {
            hub: Hub::new(detached.client),
            commands: detached.commands,
            jobs: Jobs::open(root.path()),
            root,
        }
    }

    fn remote(path: &str) -> RemoteFile {
        RemoteFile {
            path: path.into(),
            size: 100,
            attributes: FileAttributes::default(),
        }
    }

    fn nzb() -> Nzb {
        Nzb {
            username: "bob".into(),
            title: "Air - Moon Safari [FLAC]".into(),
            files: [
                (1, "Air\\Moon Safari\\CD1\\a.flac"),
                (2, "Air\\Moon Safari\\CD2\\b.flac"),
            ]
            .map(|(disc, path)| ReleaseFile {
                file: remote(path),
                disc: Some(disc),
            })
            .into(),
        }
    }

    impl Setup {
        fn sent(&mut self) -> Vec<Command> {
            std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
        }

        /// Adds a job and returns the transfers the engine would make of it.
        async fn add(&mut self) -> Vec<Transfer> {
            let added = self.jobs.add(&self.hub, nzb(), "music".into()).await;
            added.unwrap();
            let folder = self.root.path().join("dl");
            self.sent()
                .into_iter()
                .zip(1..)
                .map(|(command, id)| {
                    let Command::DownloadInto {
                        username,
                        file,
                        folders,
                    } = command
                    else {
                        panic!("unexpected {command:?}");
                    };
                    let mut local_path = folder.clone();
                    local_path.extend(folders);
                    local_path.push(file.file_name());
                    Transfer {
                        id: TransferId(id),
                        direction: Direction::Download,
                        username,
                        file,
                        local_path,
                        bytes_done: 0,
                        state: TransferState::Queued { place: None },
                    }
                })
                .collect()
        }

        fn follow(&self, transfer: &Transfer, state: TransferState, done: u64) -> Vec<Command> {
            let transfer = Transfer {
                state,
                bytes_done: done,
                ..transfer.clone()
            };
            self.jobs
                .follow(&Event::TransferUpdated(transfer), Instant::now())
                .commands
        }

        fn complete(&self, transfer: &Transfer) {
            std::fs::create_dir_all(transfer.local_path.parent().unwrap()).unwrap();
            std::fs::write(&transfer.local_path, "music").unwrap();
            assert_eq!(self.follow(transfer, TransferState::Completed, 100), []);
        }

        fn view(&self) -> JobView {
            self.jobs.list().remove(0)
        }
    }

    const QUEUED: TransferState = TransferState::Queued { place: None };

    #[tokio::test]
    async fn a_job_is_queued_then_downloading_then_complete() {
        let mut setup = setup();
        let transfers = setup.add().await;
        assert_eq!(setup.view().state, State::Queued);
        assert_eq!((setup.view().size, setup.view().bytes_left), (200, 200));

        let state = TransferState::InProgress { bytes_per_sec: 7 };
        setup.follow(&transfers[0], state, 40);
        assert_eq!(setup.view().state, State::Downloading { bytes_per_sec: 7 });
        assert_eq!(setup.view().bytes_left, 160);

        setup.complete(&transfers[0]);
        assert_eq!(setup.view().state, State::Queued);
        setup.complete(&transfers[1]);
        let view = setup.view();
        assert_eq!(view.state, State::Completed);
        assert_eq!(view.bytes_left, 0);
        let folder = view.folder.unwrap();
        assert_eq!(
            folder.parent().unwrap(),
            setup.root.path().join("dl/lidarr")
        );
        assert!(folder.join("CD1/a.flac").exists());
        assert!(folder.join("CD2/b.flac").exists());
    }

    #[tokio::test]
    async fn a_failed_file_fails_the_job_and_cancels_the_rest() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.follow(&transfers[1], QUEUED, 0);
        let failed = TransferState::Failed {
            reason: "File not shared.".into(),
        };
        assert_eq!(
            setup.follow(&transfers[0], failed, 0),
            [Command::RemoveTransfer(TransferId(2))]
        );
        assert_eq!(
            setup.view().state,
            State::Failed("a.flac: File not shared.".into())
        );
    }

    #[tokio::test]
    async fn removing_an_unfinished_file_fails_the_job_but_clearing_a_finished_one_does_not() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.complete(&transfers[0]);
        setup.follow(&transfers[1], QUEUED, 0);
        let remove = |id| {
            setup
                .jobs
                .follow(&Event::TransferRemoved(TransferId(id)), Instant::now())
                .commands
        };
        assert_eq!(remove(1), []);
        assert_eq!(setup.view().state, State::Queued);
        assert_eq!(remove(2), []);
        assert_eq!(
            setup.view().state,
            State::Failed("b.flac was removed in Seek".into())
        );
    }

    #[tokio::test]
    async fn a_job_that_gets_nothing_for_two_hours_fails_unless_logged_out_or_paused() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.follow(&transfers[0], QUEUED, 0);
        let start = Instant::now();
        let later = |minutes: u64| start + Duration::from_secs(minutes * 60 + 5);
        let check =
            |logged_in, minutes| setup.jobs.fail_stalled(logged_in, later(minutes)).commands;
        assert_eq!(check(true, 119), []);
        assert_eq!(check(false, 119), []);
        assert_eq!(check(true, 238), []);
        setup.follow(&transfers[0], TransferState::Paused, 0);
        assert_eq!(check(true, 239), []);
        setup.follow(&transfers[0], QUEUED, 0);
        assert_eq!(check(true, 358), []);
        assert_eq!(setup.view().state, State::Queued);
        assert_eq!(check(true, 359), [Command::RemoveTransfer(TransferId(1))]);
        assert_eq!(
            setup.view().state,
            State::Failed("Nothing arrived for 2 hours".into())
        );
    }

    #[tokio::test]
    async fn a_restart_keeps_jobs_and_asks_again_for_what_was_lost() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.complete(&transfers[0]);
        setup.jobs.save().await.unwrap();
        setup.jobs = Jobs::open(setup.root.path());
        assert_eq!(setup.view().state, State::Queued);
        let login = Event::Connection(ConnectionState::LoggedIn {
            username: "me".into(),
            motd: String::new(),
        });
        let again = setup.jobs.follow(&login, Instant::now()).commands;
        assert!(
            matches!(&again[..], [Command::DownloadInto { file, .. }] if *file == transfers[1].file),
            "{again:?}"
        );
        setup.follow(&transfers[1], QUEUED, 0);
        assert_eq!(setup.jobs.follow(&login, Instant::now()).commands, []);
        setup.complete(&transfers[1]);
        assert_eq!(setup.view().state, State::Completed);
    }

    #[tokio::test]
    async fn files_already_downloading_by_hand_fail_the_job_and_are_left_alone() {
        let mut setup = setup();
        let by_hand = Transfer {
            id: TransferId(9),
            direction: Direction::Download,
            username: "bob".into(),
            file: remote("Air\\Moon Safari\\CD1\\a.flac"),
            local_path: "/dl/bob/CD1/a.flac".into(),
            bytes_done: 0,
            state: QUEUED,
        };
        setup.hub.publish(Event::TransferUpdated(by_hand.clone()));
        let added = setup.jobs.add(&setup.hub, nzb(), "music".into()).await;
        added.unwrap();
        assert_eq!(setup.sent(), []);
        assert!(matches!(setup.view().state, State::Failed(_)));
        setup.follow(&by_hand, TransferState::Completed, 100);
        assert_eq!(setup.view().folder, None);
    }

    #[tokio::test]
    async fn removing_a_job_deletes_its_own_files_only_when_asked() {
        for delete_files in [true, false] {
            let mut setup = setup();
            let transfers = setup.add().await;
            setup.complete(&transfers[0]);
            setup.complete(&transfers[1]);
            let view = setup.view();
            let folder = view.folder.unwrap();
            let not_ours = folder.join("CD2").join("mine.txt");
            std::fs::write(&not_ours, "keep").unwrap();

            assert!(setup.jobs.remove(&setup.hub, &view.id, delete_files).await);
            assert_eq!(
                setup.sent(),
                [1, 2].map(|id| Command::RemoveTransfer(TransferId(id)))
            );
            assert_eq!(folder.join("CD1").exists(), !delete_files);
            assert_eq!(folder.join("CD2/b.flac").exists(), !delete_files);
            assert!(not_ours.exists());
            assert_eq!(setup.jobs.list(), []);
            assert_eq!(Jobs::open(setup.root.path()).list(), []);
            assert!(!setup.jobs.remove(&setup.hub, &view.id, true).await);
        }
    }

    #[tokio::test]
    async fn removing_the_last_file_removes_the_jobs_folder_and_nothing_above_it() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.complete(&transfers[0]);
        let view = setup.view();
        setup.jobs.remove(&setup.hub, &view.id, true).await;
        assert!(!view.folder.unwrap().exists());
        assert!(setup.root.path().join("dl/lidarr").exists());
    }

    #[tokio::test]
    async fn missed_events_are_caught_up_with() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.follow(&transfers[0], QUEUED, 0);
        let mut done = transfers[1].clone();
        done.state = TransferState::Completed;
        setup.hub.publish(Event::TransferUpdated(done));
        setup.jobs.catch_up(&setup.hub, Instant::now());
        assert_eq!(
            setup.view().state,
            State::Failed("a.flac was removed in Seek".into())
        );
        assert!(setup.view().folder.is_some());
    }

    #[test]
    fn folder_names_suit_every_system() {
        assert_eq!(
            folder_name("AC/DC - Who? \"Live\" [FLAC]", "seek-1"),
            "AC_DC - Who_ _Live_ [FLAC] seek-1"
        );
        assert_eq!(folder_name("..", "seek-1"), "seek-1");
        assert!(folder_name(&"é".repeat(300), "seek-1").len() < 200);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside() {
        let aside = "lidarr.json.unreadable";
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(FILE), "{").unwrap();
        assert_eq!(Jobs::open(root.path()).list(), []);
        assert!(root.path().join(aside).exists());

        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(FILE)).unwrap();
        assert_eq!(Jobs::open(root.path()).list(), []);
        assert!(root.path().join(aside).exists());
    }

    #[tokio::test]
    async fn a_job_that_cannot_be_saved_is_refused() {
        let mut setup = setup();
        std::fs::create_dir(setup.root.path().join("lidarr.json.new")).unwrap();
        let added = setup.jobs.add(&setup.hub, nzb(), "music".into()).await;
        assert!(added.is_err());
        assert_eq!(setup.jobs.list(), []);
        assert_eq!(setup.sent(), []);
    }

    #[tokio::test]
    async fn a_file_that_lands_after_its_job_was_removed_is_deleted_too() {
        let mut setup = setup();
        let transfers = setup.add().await;
        setup.follow(&transfers[0], TransferState::Connecting, 0);
        let id = setup.view().id;
        assert!(setup.jobs.remove(&setup.hub, &id, true).await);
        assert_eq!(setup.sent(), [Command::RemoveTransfer(TransferId(1))]);

        let late = &transfers[0].local_path;
        std::fs::create_dir_all(late.parent().unwrap()).unwrap();
        std::fs::write(late, "music").unwrap();
        let job_folder = late.parent().unwrap().parent().unwrap();
        for _ in 0..500 {
            tokio::time::sleep(Duration::from_millis(10)).await;
            if !job_folder.exists() {
                return;
            }
        }
        panic!("the late file is still there");
    }
}
