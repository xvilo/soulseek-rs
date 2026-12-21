//! The store on Postgres, through `sqlx` with queries checked at run time,
//! so building needs no database.

use std::collections::BTreeMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use slsk_core::api::ChatLine;
use slsk_core::remote::ChatTarget;
use slsk_core::state::MAX_GAPS;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tokio::sync::{mpsc, oneshot, watch};

use super::{
    Account, Cipher, History, LinkEnd, LinkPeriod, MAX_HISTORY_PAGE, RESTORE_LINES,
    RESTORE_PRIVATE_CHATS, Restored, StoreError, Write, derive_key, gaps_between,
};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

/// How often `seekd` notes it is still running, which after a crash bounds
/// how early the offline time it shows may start.
const HEARTBEAT: Duration = Duration::from_secs(30);
/// Writes waiting for the database before new ones are dropped.
const WRITE_BACKLOG: usize = 10_000;
/// How long getting a connection may take, at start and for each query.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Waits between tries of a login change the database refused.
const ACCOUNT_RETRY_FIRST: Duration = Duration::from_secs(1);
const ACCOUNT_RETRY_MAX: Duration = Duration::from_secs(60);
/// How long stopping waits for a login change to reach the database.
const ACCOUNT_CLOSE_WAIT: Duration = Duration::from_secs(10);
const ACCOUNT_PURPOSE: &str = "account";

/// A handle on the database. Clones share one connection pool and one
/// writer task.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    pool: PgPool,
    secret: Box<[u8]>,
    account_cipher: Cipher,
    run: i64,
    jobs: mpsc::Sender<Job>,
    accounts: watch::Sender<AccountJob>,
    accounts_done: watch::Receiver<u64>,
}

/// The latest change to the saved login. Only the latest matters, so a
/// newer one replaces one still waiting, and none is ever dropped.
#[derive(Clone, Default)]
struct AccountJob {
    generation: u64,
    change: Option<AccountChange>,
}

#[derive(Clone)]
enum AccountChange {
    Save(Account),
    Forget,
}

enum Job {
    Write(Write),
    Flush(oneshot::Sender<()>),
    Close(oneshot::Sender<()>),
}

impl Store {
    /// Connects to the database at `url` (`postgres://…`), brings its
    /// tables up to date, and notes that `seekd` started.
    pub async fn open(url: &str, secret: &str) -> Result<Self, StoreError> {
        Self::open_with(PgConnectOptions::from_str(url)?, secret).await
    }

    pub async fn open_with(options: PgConnectOptions, secret: &str) -> Result<Self, StoreError> {
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(CONNECT_TIMEOUT)
            .connect_with(options)
            .await?;
        MIGRATOR.run(&pool).await?;
        let now = millis(SystemTime::now());
        let run: i64 = sqlx::query_scalar(
            "INSERT INTO uptime (started_at, last_seen) VALUES ($1, $1) RETURNING id",
        )
        .bind(now)
        .fetch_one(&pool)
        .await?;
        let account_cipher = Cipher::new(secret.as_bytes(), ACCOUNT_PURPOSE);
        let (jobs, receiver) = mpsc::channel(WRITE_BACKLOG);
        let (accounts, account_jobs) = watch::channel(AccountJob::default());
        let (account_written, accounts_done) = watch::channel(0);
        let writer = Writer {
            pool: pool.clone(),
            account_cipher: account_cipher.clone(),
            run,
        };
        tokio::spawn(writer.clone().run(receiver));
        tokio::spawn(writer.run_accounts(account_jobs, account_written));
        Ok(Self {
            inner: Arc::new(Inner {
                pool,
                secret: secret.as_bytes().into(),
                account_cipher,
                run,
                jobs,
                accounts,
                accounts_done,
            }),
        })
    }

    /// For tables of their own, such as the ones the MCP endpoint keeps.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.inner.pool
    }

    /// This run of `seekd`, a row in `uptime`.
    #[must_use]
    pub fn run(&self) -> i64 {
        self.inner.run
    }

    /// A key for `purpose` derived from the secret key; see
    /// [`super::derive_key`].
    #[must_use]
    pub fn derive_key(&self, purpose: &str) -> [u8; 32] {
        derive_key(&self.inner.secret, purpose)
    }

    /// A cipher for `purpose` with a key derived from the secret key.
    #[must_use]
    pub fn cipher(&self, purpose: &str) -> Cipher {
        Cipher::new(&self.inner.secret, purpose)
    }

    /// Queues a write. Never waits: when the database has fallen too far
    /// behind, a chat line or room change is dropped with a warning. Login
    /// changes are never dropped: they are tried again until they land.
    pub fn write(&self, write: Write) {
        let change = match write {
            Write::SaveAccount(account) => AccountChange::Save(account),
            Write::ForgetAccount => AccountChange::Forget,
            write => return self.queue(write),
        };
        self.inner.accounts.send_modify(|job| {
            job.generation += 1;
            job.change = Some(change);
        });
    }

    fn queue(&self, write: Write) {
        match self.inner.jobs.try_send(Job::Write(write)) {
            Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                tracing::warn!(
                    "the database is too far behind; a chat line or change was not saved"
                );
            }
        }
    }

    /// Waits until every write queued before it was tried, and the latest
    /// login change landed.
    pub async fn flush(&self) {
        let (done, wait) = oneshot::channel();
        if self.inner.jobs.send(Job::Flush(done)).await.is_ok() {
            let _ = wait.await;
        }
        self.account_written().await;
    }

    /// Finishes the queued writes and notes that `seekd` stopped. Writes
    /// after this are dropped.
    pub async fn close(&self) {
        if tokio::time::timeout(ACCOUNT_CLOSE_WAIT, self.account_written())
            .await
            .is_err()
        {
            tracing::warn!("stopping before the database took the change to the saved login");
        }
        let (done, wait) = oneshot::channel();
        if self.inner.jobs.send(Job::Close(done)).await.is_ok() {
            let _ = wait.await;
        }
    }

    async fn account_written(&self) {
        let latest = self.inner.accounts.borrow().generation;
        let mut done = self.inner.accounts_done.clone();
        let _ = done.wait_for(|written| *written >= latest).await;
    }

    /// What to start from: rooms, recent private chats, offline times and
    /// the saved login.
    pub async fn restore(&self) -> Result<Restored, StoreError> {
        let mut rooms = BTreeMap::new();
        for room in self.joined_rooms().await? {
            let history = self
                .history(&ChatTarget::Room(room.clone()), None, 0, RESTORE_LINES)
                .await?;
            rooms.insert(room, history.lines);
        }
        let peers: Vec<String> = sqlx::query_scalar(
            "SELECT target FROM chat_messages WHERE kind = 'private'
             GROUP BY target ORDER BY max(time) DESC LIMIT $1",
        )
        .bind(i64::from(RESTORE_PRIVATE_CHATS))
        .fetch_all(self.pool())
        .await?;
        let mut private_chats = BTreeMap::new();
        for peer in peers {
            let history = self
                .history(&ChatTarget::Private(peer.clone()), None, 0, RESTORE_LINES)
                .await?;
            private_chats.insert(peer, history.lines);
        }
        let periods = self
            .link_periods(u32::try_from(MAX_GAPS + 1).unwrap_or(u32::MAX))
            .await?;
        Ok(Restored {
            rooms,
            private_chats,
            gaps: gaps_between(&periods),
            last_link: periods.last().map(|period| LinkEnd {
                at: period.to,
                earlier_run: period.run != self.run(),
            }),
            account: self.account().await,
        })
    }

    /// Lines of one conversation at or before `before`, leaving out the
    /// `skip` newest of those, at most `limit` (capped at
    /// [`MAX_HISTORY_PAGE`]).
    pub async fn history(
        &self,
        target: &ChatTarget,
        before: Option<SystemTime>,
        skip: u32,
        limit: u32,
    ) -> Result<History, StoreError> {
        let (kind, name) = target_columns(target);
        let limit = limit.clamp(1, MAX_HISTORY_PAGE);
        let rows: Vec<(String, String, DateTime<Utc>, bool)> = sqlx::query_as(
            "SELECT username, text, time, incoming FROM chat_messages
             WHERE kind = $1 AND target = $2 AND ($3::timestamptz IS NULL OR time <= $3)
             ORDER BY time DESC, id DESC OFFSET $4 LIMIT $5",
        )
        .bind(kind)
        .bind(name)
        .bind(before.map(millis))
        .bind(i64::from(skip))
        .bind(i64::from(limit) + 1)
        .fetch_all(self.pool())
        .await?;
        let more = rows.len() > limit as usize;
        let next_older = rows.get(limit as usize).map(|row| row.2.into());
        let mut lines: Vec<ChatLine> = rows
            .into_iter()
            .take(limit as usize)
            .map(|(username, text, time, incoming)| ChatLine {
                username,
                text,
                time: time.into(),
                incoming,
            })
            .collect();
        lines.reverse();
        Ok(History {
            lines,
            more,
            next_older,
        })
    }

    /// The rooms `seekd` is in, or was in when it stopped.
    pub async fn joined_rooms(&self) -> Result<Vec<String>, StoreError> {
        Ok(
            sqlx::query_scalar("SELECT name FROM joined_rooms ORDER BY name")
                .fetch_all(self.pool())
                .await?,
        )
    }

    /// The latest `limit` times `seekd` was logged in, oldest first. One that
    /// is still going, or that a crash ended, ends at its last heartbeat.
    pub async fn link_periods(&self, limit: u32) -> Result<Vec<LinkPeriod>, StoreError> {
        let rows: Vec<(i64, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
            "SELECT run_id, connected_at, coalesce(disconnected_at, last_seen) FROM server_links
             ORDER BY connected_at DESC, id DESC LIMIT $1",
        )
        .bind(i64::from(limit))
        .fetch_all(self.pool())
        .await?;
        let mut periods: Vec<LinkPeriod> = rows
            .into_iter()
            .map(|(run, from, to)| LinkPeriod {
                run,
                from: from.into(),
                to: to.into(),
            })
            .collect();
        periods.reverse();
        Ok(periods)
    }

    /// The saved login, or `None` when there is none or it can't be
    /// decrypted, as after the secret key changed.
    pub async fn account(&self) -> Option<Account> {
        let row: Option<(Vec<u8>, Vec<u8>)> =
            match sqlx::query_as("SELECT nonce, ciphertext FROM account WHERE id = 1")
                .fetch_optional(self.pool())
                .await
            {
                Ok(row) => row,
                Err(err) => {
                    tracing::warn!("could not read the saved login: {err}");
                    return None;
                }
            };
        let (nonce, ciphertext) = row?;
        let Some(plaintext) = self.inner.account_cipher.decrypt(&nonce, &ciphertext) else {
            tracing::warn!(
                "could not decrypt the saved login; was the secret key changed? Log in again to save it anew"
            );
            return None;
        };
        let text = String::from_utf8(plaintext).ok()?;
        let (username, password) = text.split_once('\0')?;
        Some(Account {
            username: username.to_owned(),
            password: password.to_owned(),
        })
    }
}

/// Times go in with millisecond precision, the precision front-ends see, so
/// a time a front-end sends back as `before` matches the line it came from.
fn millis(time: SystemTime) -> DateTime<Utc> {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    DateTime::from_timestamp_millis(i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

fn target_columns(target: &ChatTarget) -> (&'static str, &str) {
    match target {
        ChatTarget::Room(room) => ("room", room),
        ChatTarget::Private(username) => ("private", username),
    }
}

#[derive(Clone)]
struct Writer {
    pool: PgPool,
    account_cipher: Cipher,
    run: i64,
}

impl Writer {
    async fn run(self, mut jobs: mpsc::Receiver<Job>) {
        let mut heartbeat =
            tokio::time::interval_at(tokio::time::Instant::now() + HEARTBEAT, HEARTBEAT);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                job = jobs.recv() => match job {
                    Some(Job::Write(write)) => {
                        if let Err(err) = self.write(write).await {
                            tracing::warn!("could not write to the database: {err}");
                        }
                    }
                    Some(Job::Flush(done)) => {
                        let _ = done.send(());
                    }
                    Some(Job::Close(done)) => {
                        if let Err(err) = self.stopped().await {
                            tracing::warn!("could not note in the database that seekd stopped: {err}");
                        }
                        let _ = done.send(());
                        return;
                    }
                    None => return,
                },
                _ = heartbeat.tick() => {
                    if let Err(err) = self.heartbeat().await {
                        tracing::warn!("could not reach the database: {err}");
                    }
                }
            }
        }
    }

    async fn run_accounts(
        self,
        mut jobs: watch::Receiver<AccountJob>,
        written: watch::Sender<u64>,
    ) {
        while jobs.changed().await.is_ok() {
            let mut delay = ACCOUNT_RETRY_FIRST;
            loop {
                let job = jobs.borrow_and_update().clone();
                let Some(change) = job.change else {
                    break;
                };
                match self.change_account(change).await {
                    Ok(()) => {
                        written.send_replace(job.generation);
                        break;
                    }
                    Err(err) => {
                        tracing::warn!(
                            "could not change the saved login in the database, trying again in {}s: {err}",
                            delay.as_secs()
                        );
                        tokio::select! {
                            () = tokio::time::sleep(delay) => {}
                            changed = jobs.changed() => if changed.is_err() {
                                return;
                            },
                        }
                        delay = (delay * 2).min(ACCOUNT_RETRY_MAX);
                    }
                }
            }
        }
    }

    async fn change_account(&self, change: AccountChange) -> Result<(), sqlx::Error> {
        match change {
            AccountChange::Save(account) => {
                let plaintext = format!("{}\0{}", account.username, account.password);
                let (nonce, ciphertext) = self.account_cipher.encrypt(plaintext.as_bytes());
                sqlx::query(
                    "INSERT INTO account (id, nonce, ciphertext, updated_at) VALUES (1, $1, $2, now())
                     ON CONFLICT (id) DO UPDATE
                     SET nonce = excluded.nonce, ciphertext = excluded.ciphertext, updated_at = now()",
                )
                .bind(&nonce[..])
                .bind(ciphertext)
                .execute(&self.pool)
                .await?;
            }
            AccountChange::Forget => {
                sqlx::query("DELETE FROM account")
                    .execute(&self.pool)
                    .await?;
            }
        }
        Ok(())
    }

    async fn write(&self, write: Write) -> Result<(), sqlx::Error> {
        match write {
            Write::Line { target, line } => {
                let (kind, name) = target_columns(&target);
                sqlx::query(
                    "INSERT INTO chat_messages (kind, target, username, text, time, incoming)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(kind)
                .bind(name)
                .bind(&line.username)
                .bind(&line.text)
                .bind(millis(line.time))
                .bind(line.incoming)
                .execute(&self.pool)
                .await?;
            }
            Write::RoomJoined(room) => {
                sqlx::query("INSERT INTO joined_rooms (name) VALUES ($1) ON CONFLICT DO NOTHING")
                    .bind(room)
                    .execute(&self.pool)
                    .await?;
            }
            Write::RoomLeft(room) => {
                sqlx::query("DELETE FROM joined_rooms WHERE name = $1")
                    .bind(room)
                    .execute(&self.pool)
                    .await?;
            }
            Write::LinkUp(at) => {
                sqlx::query(
                    "INSERT INTO server_links (run_id, connected_at, last_seen) VALUES ($1, $2, $2)",
                )
                .bind(self.run)
                .bind(millis(at))
                .execute(&self.pool)
                .await?;
            }
            Write::LinkDown(at) => self.link_down(at).await?,
            Write::SaveAccount(account) => {
                self.change_account(AccountChange::Save(account)).await?;
            }
            Write::ForgetAccount => self.change_account(AccountChange::Forget).await?,
        }
        Ok(())
    }

    async fn link_down(&self, at: SystemTime) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE server_links SET disconnected_at = $2, last_seen = $2
             WHERE run_id = $1 AND disconnected_at IS NULL",
        )
        .bind(self.run)
        .bind(millis(at))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn heartbeat(&self) -> Result<(), sqlx::Error> {
        let now = millis(SystemTime::now());
        sqlx::query("UPDATE uptime SET last_seen = $2 WHERE id = $1")
            .bind(self.run)
            .bind(now)
            .execute(&self.pool)
            .await?;
        sqlx::query(
            "UPDATE server_links SET last_seen = $2 WHERE run_id = $1 AND disconnected_at IS NULL",
        )
        .bind(self.run)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn stopped(&self) -> Result<(), sqlx::Error> {
        let now = SystemTime::now();
        self.link_down(now).await?;
        sqlx::query("UPDATE uptime SET last_seen = $2, stopped_at = $2 WHERE id = $1")
            .bind(self.run)
            .bind(millis(now))
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
