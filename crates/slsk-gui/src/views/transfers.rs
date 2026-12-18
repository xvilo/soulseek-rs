use gpui::{AnyElement, Context};

use super::empty_state;
use crate::app::SeekApp;

pub fn sidebar(app: &mut SeekApp, _cx: &mut Context<SeekApp>) -> AnyElement {
    empty_state("transfers", "", app)
}

pub fn content(app: &mut SeekApp, _cx: &mut Context<SeekApp>) -> AnyElement {
    empty_state("transfers", "", app)
}
