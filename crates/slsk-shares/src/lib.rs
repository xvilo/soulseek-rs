//! Everything about the folders we share with other peers: scanning them,
//! answering searches and browse requests, and caching the scan on disk.
//!
//! The library is synchronous; the engine runs it on a blocking task.

mod attributes;
mod model;
mod scanner;
#[cfg(test)]
mod test_support;
mod virtual_root;
mod walk;

pub use model::{
    ScannedFile, ScannedFolder, ScannedShare, ScannedShares, StoredAttributes, Timestamp,
};
pub use scanner::{ScanResult, Scanner, ShareConfig};
