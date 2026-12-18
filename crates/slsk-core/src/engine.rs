//! The engine task. It owns every connection and turns commands into
//! protocol traffic and protocol traffic into events.

use slsk_config::paths::Paths;
use slsk_config::settings::Settings;
use tokio::sync::mpsc;

use crate::api::{Command, Event};

pub(crate) async fn run(
    paths: Paths,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<Event>,
) {
    let _ = paths.ensure_dirs();
    let loaded = Settings::load(&paths);
    let _ = events.send(Event::SettingsChanged(Box::new(loaded.settings)));
    while let Some(command) = commands.recv().await {
        tracing::debug!(?command, "command not handled yet");
    }
}
