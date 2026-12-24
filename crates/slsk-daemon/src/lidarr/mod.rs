//! Lets Lidarr search Soulseek and download from it, by answering as two
//! things it already knows: a Newznab indexer and a `SABnzbd` download client.
//! Both are off unless `seekd` is given a key for them.

mod jobs;
mod matching;
mod newznab;
mod nzb;
mod quality;
mod sabnzbd;
mod xml;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get;

use crate::hub::Hub;
pub use jobs::Jobs;
use newznab::Offers;

/// The category to give Lidarr for the download client.
const CATEGORY: &str = "music";

#[derive(Clone)]
struct Lidarr {
    hub: Arc<Hub>,
    key: Arc<str>,
    offers: Arc<Offers>,
    jobs: Arc<Jobs>,
    search_wait: Duration,
}

pub fn routes(hub: Arc<Hub>, key: &str, jobs: Arc<Jobs>, search_wait: Duration) -> Router {
    Router::new()
        .route(newznab::PATH, get(newznab::api))
        .route(sabnzbd::PATH, get(sabnzbd::api).post(sabnzbd::api))
        .with_state(Lidarr {
            hub,
            key: key.into(),
            offers: Arc::default(),
            jobs,
            search_wait,
        })
}
