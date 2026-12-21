//! A database of its own for each test, on the Postgres server
//! `SEEK_TEST_DATABASE_URL` points at, such as
//! `postgres://seek:seek@127.0.0.1:5432/seek` from
//! `docker compose --profile postgres up postgres`.

use slsk_daemon::store::Store;
use sqlx::{AssertSqlSafe, PgPool};

/// A database of its own for one test, on the server
/// `SEEK_TEST_DATABASE_URL` points at.
pub struct TestDatabase {
    admin: PgPool,
    name: String,
    pub url: String,
}

impl TestDatabase {
    pub async fn create() -> Option<Self> {
        let Some(base) = std::env::var("SEEK_TEST_DATABASE_URL")
            .ok()
            .filter(|url| !url.is_empty())
        else {
            eprintln!("SEEK_TEST_DATABASE_URL is not set, so this test checks nothing");
            return None;
        };
        let admin = PgPool::connect(&base).await.unwrap();
        let name = format!("seek_test_{:016x}", rand::random::<u64>());
        // The name is made here of hex digits only.
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .unwrap();
        let url = with_database(&base, &name);
        Some(Self { admin, name, url })
    }

    pub async fn open(&self, secret: &str) -> Store {
        Store::open(&self.url, secret).await.unwrap()
    }

    pub async fn remove(self) {
        sqlx::query(AssertSqlSafe(format!(
            "DROP DATABASE {} WITH (FORCE)",
            self.name
        )))
        .execute(&self.admin)
        .await
        .unwrap();
    }
}

/// `base` with its database name replaced.
fn with_database(base: &str, name: &str) -> String {
    let (address, query) = base.split_once('?').unwrap_or((base, ""));
    let host_start = address.find("://").map_or(0, |at| at + 3);
    let path_start = address[host_start..]
        .find('/')
        .map_or(address.len(), |at| host_start + at);
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    format!("{}/{name}{query}", &address[..path_start])
}
