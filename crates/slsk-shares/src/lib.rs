//! Everything about the folders we share with other peers: scanning them,
//! answering searches and browse requests, and caching the scan on disk.
//!
//! The library is synchronous; the engine runs it on a blocking task.

mod attributes;
mod cache;
mod index;
mod model;
mod query;
mod scanner;
#[cfg(test)]
mod test_support;
mod virtual_root;
mod walk;
mod words;

pub use cache::{load_cache, save_cache};
pub use index::{DEFAULT_MAX_RESULTS, ShareIndex};
pub use model::{
    ScannedFile, ScannedFolder, ScannedShare, ScannedShares, StoredAttributes, Timestamp,
};
pub use scanner::{ScanResult, Scanner, ShareConfig};
