//! The indexer: a small part of the Newznab API, as Lidarr uses it.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, UNIX_EPOCH};

use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use slsk_core::EngineConfig;

use super::Lidarr;
use super::matching::{FIRST_PUBLISHED, Release, Wanted, drop_cut_short, releases};
use super::nzb::Nzb;
use super::xml::escape;
use crate::http::token_matches;
use crate::metrics::Source;
use crate::search::{self, SearchError, Start};

pub const PATH: &str = "/lidarr/newznab/api";

/// How long a search waits when `seekd` searched a lot lately. Together with
/// the search itself it stays under the 100 seconds Lidarr waits.
const PATIENCE: Duration = Duration::from_secs(60);
/// How many files the remembered releases may hold together: some 25 MB, and
/// the releases of at least 80 searches.
const MAX_OFFERED_FILES: usize = 100_000;

const ALL_AUDIO: u16 = 3000;

const CAPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<caps>
<server title="Seek"/>
<limits max="100" default="100"/>
<searching>
<search available="no" supportedParams="q"/>
<tv-search available="no" supportedParams="q"/>
<movie-search available="no" supportedParams="q"/>
<audio-search available="yes" supportedParams="q,artist,album" searchEngine="raw"/>
</searching>
<categories><category id="3000" name="Audio"><subcat id="3010" name="MP3"/><subcat id="3040" name="Lossless"/></category></categories>
</caps>
"#;

/// What earlier searches found, so a release can be fetched by its id. Lidarr
/// drops a release that isn't here any more, such as one found before `seekd`
/// restarted, until its next search.
#[derive(Default)]
pub struct Offers(Mutex<VecDeque<Release>>);

impl Offers {
    fn offers(&self) -> MutexGuard<'_, VecDeque<Release>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, releases: &[Release]) {
        let mut offers = self.offers();
        offers.retain(|offer| releases.iter().all(|release| release.id != offer.id));
        offers.extend(releases.iter().cloned());
        let mut files: usize = offers.iter().map(|offer| offer.files.len()).sum();
        while files > MAX_OFFERED_FILES
            && let Some(oldest) = offers.pop_front()
        {
            files -= oldest.files.len();
        }
    }

    fn get(&self, id: &str) -> Option<Release> {
        self.offers().iter().find(|offer| offer.id == id).cloned()
    }
}

pub async fn api(
    State(lidarr): State<Lidarr>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let param = |name: &str| {
        query
            .get(name)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
    };
    if !token_matches(param("apikey"), &lidarr.key) {
        return error(100, "Incorrect API key");
    }
    match param("t") {
        Some("caps") => xml(CAPS.to_owned()),
        Some("get") => match param("id").and_then(|id| lidarr.offers.get(id)) {
            Some(release) => nzb(release),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        Some("music") => {
            if param("offset").is_some_and(|offset| offset != "0") {
                return feed(&lidarr, &[]);
            }
            if lidarr.hub.status().logged_in_as.is_none() {
                return error(900, "Seek isn't logged in to Soulseek");
            }
            let wanted = match (param("artist"), param("album")) {
                (None, None) => return feed(&lidarr, &[placeholder()]),
                (Some(artist), Some(album)) => Wanted {
                    artist: artist.to_owned(),
                    album: album.to_owned(),
                    year: param("year").and_then(|year| year.parse().ok()),
                },
                _ => return feed(&lidarr, &[]),
            };
            let categories: Vec<u16> = param("cat")
                .unwrap_or_default()
                .split(',')
                .filter_map(|category| category.trim().parse().ok())
                .collect();
            search(&lidarr, &wanted, &categories).await
        }
        _ => error(203, "Function not available"),
    }
}

async fn search(lidarr: &Lidarr, wanted: &Wanted, categories: &[u16]) -> Response {
    let Some(query) = wanted.query() else {
        return feed(lidarr, &[]);
    };
    let mut closing = lidarr.hub.closing();
    let stopping = async move {
        let _ = closing.wait_for(|closing| *closing).await;
    };
    let start = Start::WhenThereIsRoom(PATIENCE);
    let limit = EngineConfig::default().max_results_per_search;
    let found = search::collect(
        &lidarr.hub,
        query,
        Source::Lidarr,
        start,
        lidarr.search_wait,
        limit,
        stopping,
    )
    .await;
    match found {
        Ok(results) => {
            let count = results.len();
            let mut releases = releases(wanted, drop_cut_short(results, limit));
            releases.retain(|release| {
                categories.is_empty()
                    || categories.contains(&ALL_AUDIO)
                    || categories.contains(&release.category)
            });
            tracing::info!(
                artist = %wanted.artist,
                album = %wanted.album,
                results = count,
                releases = releases.len(),
                "searched for Lidarr"
            );
            lidarr.offers.add(&releases);
            feed(lidarr, &releases)
        }
        Err(SearchError::TooFast(room_in)) => (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, (room_in.as_secs() + 1).to_string())],
            "Seek searched a lot lately and has to wait",
        )
            .into_response(),
        Err(SearchError::TooManyFrontEnds) => error(900, "Too many apps are attached to seekd"),
    }
}

/// What Lidarr gets when it asks for the newest releases, which Soulseek
/// can't tell. Its connection test fails on an empty answer, so there's one
/// that is no artist's and that can't be downloaded.
fn placeholder() -> Release {
    Release {
        id: "none".into(),
        title: "Seek only answers searches".into(),
        username: String::new(),
        size: 1,
        published: UNIX_EPOCH + FIRST_PUBLISHED,
        category: ALL_AUDIO,
        files: Vec::new(),
    }
}

fn feed(lidarr: &Lidarr, releases: &[Release]) -> Response {
    let mut items = String::new();
    for release in releases {
        let Release {
            id, size, category, ..
        } = release;
        let title = escape(&release.title);
        let published = httpdate::fmt_http_date(release.published);
        // Relative, since only Lidarr knows by which address it reached us.
        let link = escape(&format!("{PATH}?t=get&id={id}&apikey={}", lidarr.key));
        let _ = writeln!(
            items,
            r#"<item><title>{title}</title><guid isPermaLink="false">{id}</guid><link>{link}</link><pubDate>{published}</pubDate><category>{category}</category><enclosure url="{link}" length="{size}" type="application/x-nzb"/><newznab:attr name="category" value="{category}"/><newznab:attr name="size" value="{size}"/></item>"#
        );
    }
    let total = releases.len();
    xml(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:newznab="http://www.newznab.com/DTD/2010/feeds/attributes/">
<channel><title>Seek</title><description>Soulseek through Seek</description>
<newznab:response offset="0" total="{total}"/>
{items}</channel>
</rss>
"#
    ))
}

fn nzb(release: Release) -> Response {
    let name = format!("attachment; filename=\"{}.nzb\"", release.id);
    (
        [
            (header::CONTENT_TYPE, "application/x-nzb".to_owned()),
            (header::CONTENT_DISPOSITION, name),
        ],
        Nzb::from(release).to_xml(),
    )
        .into_response()
}

/// Newznab reports errors in the body of a successful answer.
fn error(code: u16, description: &str) -> Response {
    let description = escape(description);
    xml(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<error code="{code}" description="{description}"/>
"#
    ))
}

fn xml(body: String) -> Response {
    ([(header::CONTENT_TYPE, "application/xml")], body).into_response()
}
