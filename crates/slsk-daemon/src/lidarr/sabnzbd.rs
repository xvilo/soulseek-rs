//! The download client: the part of `SABnzbd`'s API Lidarr uses.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{FromRequest, Multipart, Query, Request, State};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::jobs::{FOLDER, JobView, State as JobState};
use super::nzb::Nzb;
use super::{CATEGORY, Lidarr};
use crate::http::token_matches;

pub const PATH: &str = "/lidarr/sabnzbd/api";

/// A version Lidarr knows how to talk to.
const VERSION: &str = "4.3.3";
/// What `SABnzbd` calls a download without a category.
const NO_CATEGORY: &str = "*";

pub async fn api(
    State(lidarr): State<Lidarr>,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let param = |name: &str| query.get(name).map(String::as_str);
    let mode = param("mode").unwrap_or_default();
    if mode == "version" {
        return Json(json!({ "version": VERSION })).into_response();
    }
    if !token_matches(param("apikey"), &lidarr.key) {
        return error("API Key Incorrect");
    }
    let answer = match (mode, param("name")) {
        ("get_config", _) => config(&lidarr).await,
        ("fullstatus", _) => json!({ "status": { "completedir": downloads_folder(&lidarr) } }),
        ("queue" | "history", Some("delete")) => {
            let id = param("value").unwrap_or_default();
            let delete_files = param("del_files") == Some("1");
            let removed = lidarr.jobs.remove(&lidarr.hub, id, delete_files).await;
            json!({ "status": true, "nzo_ids": if removed { vec![id] } else { Vec::new() } })
        }
        ("queue", _) => queue(&lidarr.jobs.list()),
        ("history", _) => {
            let limit = param("limit").and_then(|limit| limit.parse().ok());
            history(&lidarr.jobs.list(), limit)
        }
        ("addfile", _) => {
            let category = param("cat").filter(|category| !category.is_empty());
            let category = category.unwrap_or(NO_CATEGORY).to_owned();
            let Some(nzb) = posted_nzb(request).await else {
                return error("This client only takes downloads found by Seek's own indexer");
            };
            match lidarr.jobs.add(&lidarr.hub, nzb, category).await {
                Ok(id) => json!({ "status": true, "nzo_ids": [id] }),
                Err(err) => return error(&format!("Seek couldn't save the download: {err}")),
            }
        }
        _ => return error("not implemented"),
    };
    Json(answer).into_response()
}

fn error(text: &str) -> Response {
    Json(json!({ "status": false, "error": text })).into_response()
}

async fn posted_nzb(request: Request) -> Option<Nzb> {
    let mut form = Multipart::from_request(request, &()).await.ok()?;
    while let Ok(Some(field)) = form.next_field().await {
        if field.file_name().is_some() {
            return Nzb::parse(&field.bytes().await.ok()?);
        }
    }
    None
}

fn downloads_folder(lidarr: &Lidarr) -> Option<std::path::PathBuf> {
    lidarr.hub.read_state(|state| {
        let settings = state.settings.as_ref()?;
        Some(settings.downloads.folder.clone())
    })
}

async fn config(lidarr: &Lidarr) -> Value {
    let folder = downloads_folder(lidarr);
    if let Some(folder) = folder.clone() {
        // Lidarr warns when it can't see the folder downloads end up in.
        let _ = tokio::fs::create_dir_all(folder.join(FOLDER)).await;
    }
    json!({ "config": {
        "misc": {
            "complete_dir": folder,
            "pre_check": false,
            "enable_tv_sorting": false,
            "tv_categories": [],
            "enable_movie_sorting": false,
            "movie_categories": [],
            "enable_date_sorting": false,
            "date_categories": [],
            "history_retention": "",
            "history_retention_option": "all",
            "history_retention_number": 0,
        },
        "categories": [
            { "name": NO_CATEGORY, "order": 0, "pp": "3", "script": "None", "dir": FOLDER, "priority": 0 },
            { "name": CATEGORY, "order": 1, "pp": "", "script": "Default", "dir": FOLDER, "priority": -100 },
        ],
        "servers": [],
    } })
}

fn queue(jobs: &[JobView]) -> Value {
    let slots: Vec<Value> = jobs
        .iter()
        .filter_map(|job| {
            let (status, bytes_per_sec) = match job.state {
                JobState::Queued => ("Queued", 0),
                JobState::Downloading { bytes_per_sec } => ("Downloading", bytes_per_sec),
                JobState::Completed | JobState::Failed(_) => return None,
            };
            Some((job, status, bytes_per_sec))
        })
        .enumerate()
        .map(|(index, (job, status, bytes_per_sec))| {
            let done = job.size.saturating_sub(job.bytes_left);
            json!({
                "status": status,
                "index": index,
                "timeleft": time_left(job.bytes_left, bytes_per_sec),
                "mb": megabytes(job.size),
                "mbleft": megabytes(job.bytes_left),
                "percentage": (done * 100).checked_div(job.size).unwrap_or(0),
                "filename": job.title,
                "priority": "Normal",
                "cat": job.category,
                "nzo_id": job.id,
            })
        })
        .collect();
    json!({ "queue": { "paused": false, "slots": slots } })
}

/// Newest first, like `SABnzbd`. A `limit` of 0 means all.
fn history(jobs: &[JobView], limit: Option<usize>) -> Value {
    let slots: Vec<Value> = jobs
        .iter()
        .rev()
        .filter_map(|job| {
            let (status, reason) = match &job.state {
                JobState::Completed => ("Completed", ""),
                JobState::Failed(reason) => ("Failed", reason.as_str()),
                JobState::Queued | JobState::Downloading { .. } => return None,
            };
            Some(json!({
                "status": status,
                "fail_message": reason,
                "name": job.title,
                "nzb_name": format!("{}.nzb", job.title),
                "category": job.category,
                "bytes": job.size,
                "download_time": 0,
                "storage": job.folder.as_deref().unwrap_or("".as_ref()),
                "nzo_id": job.id,
            }))
        })
        .take(limit.filter(|&limit| limit > 0).unwrap_or(usize::MAX))
        .collect();
    json!({ "history": { "slots": slots } })
}

fn time_left(bytes: u64, bytes_per_sec: u64) -> String {
    let seconds = bytes.checked_div(bytes_per_sec).unwrap_or(0);
    format!(
        "{}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// Sizes are far below the 2^53 bytes an `f64` counts exactly.
#[allow(clippy::cast_precision_loss)]
fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, state: JobState) -> JobView {
        JobView {
            id: id.into(),
            title: "Air - Moon Safari [FLAC]".into(),
            category: CATEGORY.into(),
            state,
            size: 4 * 1024 * 1024,
            bytes_left: 1024 * 1024,
            folder: Some("/dl/lidarr/x".into()),
        }
    }

    #[test]
    fn unfinished_jobs_are_in_the_queue_and_finished_ones_in_the_history() {
        let jobs = [
            job("a", JobState::Queued),
            job("b", JobState::Completed),
            job("c", JobState::Downloading { bytes_per_sec: 256 }),
            job("d", JobState::Failed("gone".into())),
        ];
        let queue = queue(&jobs);
        let slots = queue["queue"]["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0]["status"], "Queued");
        assert_eq!(slots[0]["timeleft"], "0:00:00");
        assert_eq!(slots[1]["nzo_id"], "c");
        assert_eq!(slots[1]["index"], 1);
        assert_eq!(slots[1]["timeleft"], "1:08:16");
        assert_eq!(slots[1]["mb"], 4.0);
        assert_eq!(slots[1]["mbleft"], 1.0);
        assert_eq!(slots[1]["percentage"], 75);

        let answer = history(&jobs, Some(0));
        let slots = answer["history"]["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[0]["status"], "Failed");
        assert_eq!(slots[0]["fail_message"], "gone");
        assert_eq!(slots[1]["storage"], "/dl/lidarr/x");
        let first = history(&jobs, Some(1));
        assert_eq!(first["history"]["slots"].as_array().unwrap().len(), 1);
    }
}
