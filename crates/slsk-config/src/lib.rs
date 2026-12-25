//! Everything the app remembers between runs: settings, themes, the stored
//! password, and the lock that keeps two copies from running at once.

pub mod credentials;
pub mod instance;
pub mod paths;
pub mod recent_emoji;
pub mod resolved;
pub mod servers;
pub mod settings;
pub mod theme;
pub mod watch;
