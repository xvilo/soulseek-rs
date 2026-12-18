use gpui::{AnyElement, Context, Window};

use super::empty_state;
use crate::app::SeekApp;

pub fn sidebar(app: &mut SeekApp, _cx: &mut Context<SeekApp>) -> AnyElement {
    empty_state("settings", "", app)
}

pub fn content(app: &mut SeekApp, _window: &mut Window, _cx: &mut Context<SeekApp>) -> AnyElement {
    empty_state("settings", "", app)
}
