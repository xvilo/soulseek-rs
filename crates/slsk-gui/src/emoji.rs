//! Emoji in the message boxes: the picker, and the matches for a `:name`
//! being typed.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Entity, Focusable, Pixels, ScrollStrategy, Subscription,
    UniformListScrollHandle, Window,
};
use gpui_component::input::{InputEvent, InputState};
use slsk_config::recent_emoji::RecentEmoji;
use slsk_core::emoji::{Emoji, Found, closed_code, groups, search, typed_code};

use crate::app::SeekApp;
use crate::inputs::Inputs;
use crate::model::emoji::{EmojiList, Move};

const MAX_MATCHES: usize = 8;

#[derive(Debug, Default)]
pub struct EmojiUi {
    pub picker: Option<Picker>,
    pub matches: Option<Matches>,
    /// Where the code is that Escape closed the matches for.
    dismissed: Option<usize>,
    recent: RecentEmoji,
    /// Where the button that opens the picker was last drawn.
    pub button: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Debug)]
pub struct Picker {
    pub composer: Entity<InputState>,
    pub list: EmojiList,
    pub active: usize,
    pub searching: bool,
    pub scroll: UniformListScrollHandle,
    /// The ones from before it opened, so emoji don't move under the pointer.
    recent: Vec<&'static Emoji>,
}

#[derive(Debug)]
pub struct Matches {
    pub composer: Entity<InputState>,
    pub query: String,
    pub found: Vec<Found>,
    pub active: usize,
    range: Range<usize>,
}

impl Picker {
    pub fn highlighted(&self) -> Option<&'static Emoji> {
        self.list.shown.get(self.active).copied()
    }

    pub fn has_recent(&self) -> bool {
        !self.recent.is_empty()
    }

    /// The category in view, when it isn't showing what a search found.
    pub fn category(&self, row_height: Pixels) -> Option<usize> {
        if self.searching {
            return None;
        }
        let scroll = self.scroll.0.borrow();
        let row = scroll.deferred_scroll_to_item.as_ref().map_or_else(
            || {
                let above = -scroll.base_handle.offset().y / row_height;
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a few hundred rows at most, and never negative"
                )]
                let row = (above + 0.05).max(0.0) as usize;
                row
            },
            |pending| pending.item_index,
        );
        Some(self.list.category_at(row))
    }
}

/// Follows what is typed in the message boxes and in the picker's search.
pub fn subscribe(
    inputs: &Inputs,
    window: &mut Window,
    cx: &mut Context<SeekApp>,
) -> Vec<Subscription> {
    let mut subscriptions = vec![cx.subscribe_in(
        &inputs.emoji_search,
        window,
        |app, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                app.search_emoji(cx);
            }
        },
    )];
    for composer in [&inputs.chat_composer, &inputs.room_composer] {
        subscriptions.push(cx.subscribe_in(
            composer,
            window,
            |app, composer, event: &InputEvent, window, cx| match event {
                InputEvent::Change => app.replace_closed_code(composer, window, cx),
                InputEvent::Blur => app.close_emoji_matches(cx),
                _ => {}
            },
        ));
        // Moving the caret is no `Change`, but can leave the code.
        subscriptions.push(
            cx.observe_in(composer, window, |app, composer, window, cx| {
                app.find_emoji_matches(&composer, window, cx);
            }),
        );
    }
    subscriptions
}

impl SeekApp {
    pub fn load_recent_emoji(&mut self) {
        if let Some(files) = &self.server_files {
            self.ui.emoji.recent = RecentEmoji::load(&files.paths);
        }
    }

    pub fn toggle_emoji_picker(
        &mut self,
        composer: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ui.emoji.picker.is_some() {
            self.leave_emoji_picker(window, cx);
            return;
        }
        let recent: Vec<&Emoji> = self
            .ui
            .emoji
            .recent
            .recent
            .iter()
            .filter_map(|text| {
                groups()
                    .iter()
                    .flat_map(|group| &group.emoji)
                    .find(|emoji| emoji.text == text)
            })
            .collect();
        Inputs::set(&self.inputs.emoji_search, "", window, cx);
        self.ui.emoji.matches = None;
        self.ui.emoji.picker = Some(Picker {
            composer: composer.clone(),
            list: EmojiList::all(&recent),
            active: 0,
            searching: false,
            scroll: UniformListScrollHandle::new(),
            recent,
        });
        self.inputs
            .emoji_search
            .update(cx, |search, cx| search.focus(window, cx));
        cx.notify();
    }

    pub fn close_emoji_picker(&mut self, cx: &mut Context<Self>) {
        self.ui.emoji.picker = None;
        cx.notify();
    }

    /// Closes the picker and goes back to the message.
    pub fn leave_emoji_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = self.ui.emoji.picker.take() {
            picker
                .composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        cx.notify();
    }

    fn search_emoji(&mut self, cx: &mut Context<Self>) {
        let query = self.inputs.text(&self.inputs.emoji_search, cx);
        if let Some(picker) = &mut self.ui.emoji.picker {
            picker.searching = !query.trim().is_empty();
            picker.list = if picker.searching {
                EmojiList::found(&query)
            } else {
                EmojiList::all(&picker.recent)
            };
            picker.active = 0;
            picker.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
            cx.notify();
        }
    }

    pub fn show_emoji_category(
        &mut self,
        category: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Inputs::set(&self.inputs.emoji_search, "", window, cx);
        let Some(picker) = &mut self.ui.emoji.picker else {
            return;
        };
        if picker.searching {
            picker.searching = false;
            picker.list = EmojiList::all(&picker.recent);
        }
        let Some((row, _)) = picker.list.categories().nth(category) else {
            return;
        };
        picker.active = picker.list.first_after(row).unwrap_or(0);
        picker
            .scroll
            .scroll_to_item_strict(row, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn step_emoji_category(
        &mut self,
        back: bool,
        row_height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picker = self.ui.emoji.picker.as_ref();
        let Some(category) = picker.and_then(|picker| picker.category(row_height)) else {
            return;
        };
        let next = if back {
            category.checked_sub(1)
        } else {
            Some(category + 1)
        };
        if let Some(next) = next {
            self.show_emoji_category(next, window, cx);
        }
    }

    pub fn move_in_emoji_picker(&mut self, step: Move, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.ui.emoji.picker {
            picker.active = picker.list.moved(picker.active, step);
            if let Some(row) = picker.list.row_of(picker.active) {
                picker.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
            cx.notify();
        }
    }

    pub fn point_at_emoji(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.ui.emoji.picker
            && picker.active != place
        {
            picker.active = place;
            cx.notify();
        }
    }

    pub fn pick_emoji(
        &mut self,
        place: usize,
        stay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &self.ui.emoji.picker else {
            return;
        };
        let Some(emoji) = picker.list.shown.get(place).copied() else {
            return;
        };
        self.insert_emoji(&picker.composer.clone(), emoji, None, window, cx);
        if !stay {
            self.leave_emoji_picker(window, cx);
        }
    }

    /// In place of `range`, or of what is selected.
    fn insert_emoji(
        &mut self,
        composer: &Entity<InputState>,
        emoji: &Emoji,
        range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        composer.update(cx, |composer, cx| {
            if let Some(range) = range {
                composer.set_selected_range(range, cx);
            }
            composer.replace(emoji.text, window, cx);
        });
        self.ui.emoji.recent.add(emoji.text);
        if let Some(files) = &self.server_files {
            // Losing this list is no reason to interrupt someone's message.
            let _ = self.ui.emoji.recent.save(&files.paths);
        }
    }

    fn replace_closed_code(
        &mut self,
        composer: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, cursor) = text_and_cursor(composer, cx);
        if let Some((range, emoji)) = cursor.and_then(|cursor| closed_code(&text, cursor)) {
            self.insert_emoji(composer, emoji, Some(range), window, cx);
        }
    }

    fn find_emoji_matches(
        &mut self,
        composer: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, cursor) = text_and_cursor(composer, cx);
        let range = cursor.and_then(|cursor| typed_code(&text, cursor));
        if range.as_ref().map(|range| range.start) != self.ui.emoji.dismissed {
            self.ui.emoji.dismissed = None;
        }
        let focused = composer.focus_handle(cx).is_focused(window);
        let range = range.filter(|range| {
            focused
                && self.ui.emoji.picker.is_none()
                && self.ui.emoji.dismissed != Some(range.start)
        });
        let query = range
            .as_ref()
            .map(|range| text[range.start + 1..range.end].to_lowercase());
        let shown = self.ui.emoji.matches.as_ref();
        if shown.map(|shown| (&shown.query, &shown.range)) == query.as_ref().zip(range.as_ref()) {
            return;
        }
        self.ui.emoji.matches = query.zip(range).and_then(|(query, range)| {
            let found = search(&query, MAX_MATCHES);
            (!found.is_empty()).then(|| Matches {
                composer: composer.clone(),
                query,
                found,
                active: 0,
                range,
            })
        });
        cx.notify();
    }

    fn close_emoji_matches(&mut self, cx: &mut Context<Self>) {
        if self.ui.emoji.matches.take().is_some() {
            cx.notify();
        }
    }

    pub fn dismiss_emoji_matches(&mut self, cx: &mut Context<Self>) {
        self.ui.emoji.dismissed = self
            .ui
            .emoji
            .matches
            .as_ref()
            .map(|matches| matches.range.start);
        self.close_emoji_matches(cx);
    }

    pub fn point_at_emoji_match(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(matches) = &mut self.ui.emoji.matches
            && matches.active != index
        {
            matches.active = index;
            cx.notify();
        }
    }

    pub fn move_in_emoji_matches(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(matches) = &mut self.ui.emoji.matches {
            let count = matches.found.len();
            let step = if down { 1 } else { count - 1 };
            matches.active = (matches.active + step) % count;
            cx.notify();
        }
    }

    pub fn pick_emoji_match(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(matches) = self.ui.emoji.matches.take() else {
            return;
        };
        if let Some(found) = matches.found.get(index) {
            let range = Some(matches.range);
            self.insert_emoji(&matches.composer, found.emoji, range, window, cx);
        }
        cx.notify();
    }
}

/// The cursor is `None` while text is selected.
fn text_and_cursor(composer: &Entity<InputState>, cx: &App) -> (String, Option<usize>) {
    let composer = composer.read(cx);
    let selected = composer.selected_range();
    let cursor = selected.is_empty().then(|| composer.cursor());
    (composer.value().to_string(), cursor)
}
