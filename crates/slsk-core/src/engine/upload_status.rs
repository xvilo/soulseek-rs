//! What we tell peers about our uploads in search results and user info.

use slsk_config::settings::Settings;

/// The transfer module keeps these numbers current through
/// `Engine::upload_status`. Until it exists, every slot is free and the
/// queue is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct UploadStatus {
    pub total_slots: u32,
    pub slots_free: bool,
    pub queue_length: u32,
    /// Bytes per second, as the server reports it to others.
    pub avg_speed: u32,
}

impl UploadStatus {
    pub fn idle(settings: &Settings) -> Self {
        Self {
            total_slots: settings.limits.upload_slots,
            slots_free: true,
            queue_length: 0,
            avg_speed: 0,
        }
    }
}
