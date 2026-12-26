//! Our searches, and answering other users' searches from our shares.
//!
//! The server passes our query on; peers with matches connect to us and
//! send a `SearchResponse` carrying the token we chose. Other users'
//! searches reach us from the server or our distributed parent, and we
//! connect to the searcher when we have matches.

use std::collections::HashMap;
use std::sync::Arc;

use slsk_proto::peer::PeerMessage;
use slsk_proto::server::ToServer;
use slsk_proto::types::FileEntry;
use slsk_shares::DEFAULT_MAX_RESULTS;

use super::{Background, Engine};
use crate::api::{Event, RemoteFile, SearchId, SearchResult};

/// Shorter queries match a large part of any share and are mostly typos
/// or probes, so they get no answer.
const MIN_QUERY_CHARS: usize = 3;

#[derive(Default)]
pub(super) struct Searches {
    by_token: HashMap<u32, RunningSearch>,
    tokens: HashMap<SearchId, u32>,
}

struct RunningSearch {
    id: SearchId,
    results: usize,
}

/// What a peer says about its upload queue alongside its results.
#[derive(Debug, Clone, Copy)]
pub(super) struct PeerStatus {
    pub slot_free: bool,
    pub avg_speed: u32,
    pub queue_length: u32,
}

impl Engine {
    pub(super) fn start_search(&mut self, id: SearchId, query: String) {
        if !self.ensure_logged_in() {
            return;
        }
        let token = self.next_token();
        self.searches
            .by_token
            .insert(token, RunningSearch { id, results: 0 });
        self.searches.tokens.insert(id, token);
        self.send(ToServer::FileSearch { token, query });
    }

    pub(super) fn cancel_search(&mut self, id: SearchId) {
        if let Some(token) = self.searches.tokens.remove(&id) {
            self.searches.by_token.remove(&token);
        }
    }

    pub(super) fn search_response_received(
        &mut self,
        username: &str,
        token: u32,
        files: Vec<FileEntry>,
        status: PeerStatus,
    ) {
        if self.is_banned(username) || self.is_ignored(username) {
            return;
        }
        let cap = self.config.max_results_per_search;
        let Some(search) = self.searches.by_token.get_mut(&token) else {
            return;
        };
        let room = cap.saturating_sub(search.results);
        let results: Vec<SearchResult> = files
            .into_iter()
            .take(room)
            .map(|file| SearchResult {
                username: username.to_owned(),
                file: RemoteFile {
                    path: file.name,
                    size: file.size,
                    attributes: file.attributes,
                },
                slot_free: status.slot_free,
                avg_speed: status.avg_speed,
                queue_length: status.queue_length,
            })
            .collect();
        if results.is_empty() {
            return;
        }
        search.results += results.len();
        let id = search.id;
        self.emit(Event::SearchResults { id, results });
    }

    /// Looks the query up off the engine task and, when anything matches,
    /// sends the results to the searcher.
    pub(super) fn answer_search(&self, username: String, token: u32, query: &str) {
        if username == self.session.username() {
            return;
        }
        self.config.stats.searches_received.add(1);
        let answerable = self.session.is_logged_in()
            && !self.is_banned(&username)
            && query.trim().chars().count() >= MIN_QUERY_CHARS
            && self.shares.has_files();
        if !answerable {
            return;
        }
        let excluded = self.shares.excluded_phrases.clone();
        let query = query.to_owned();
        let ours = self.session.username().to_owned();
        let status = self.upload_status;
        let answered = Arc::clone(&self.config.stats.searches_answered);
        self.with_index(move |index| {
            let results = index.search(&query, &excluded, DEFAULT_MAX_RESULTS);
            if results.is_empty() {
                return None;
            }
            answered.add(1);
            Some(Background::SendToPeer {
                username,
                message: PeerMessage::SearchResponse {
                    username: ours,
                    token,
                    results,
                    slot_free: status.slots_free,
                    avg_speed: status.avg_speed,
                    queue_length: status.queue_length,
                    private_results: Vec::new(),
                },
            })
        });
    }
}
