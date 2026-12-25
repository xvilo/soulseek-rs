//! The message box under a conversation, with its emoji picker and the
//! matches for a `:name` being typed.

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Stateful, StatefulInteractiveElement,
    Styled, Window, canvas, deferred, div, px, relative, transparent_black, uniform_list,
};
use gpui_component::input::{
    Enter, Escape, IndentInline, Input, InputState, MoveDown, MoveLeft, MoveRight, MoveUp,
    OutdentInline,
};
use gpui_component::{Icon, Sizable};
use gpui_kit_assets::IconName;
use slsk_core::emoji::Found;

use crate::app::SeekApp;
use crate::components::button::icon_button;
use crate::emoji::{Matches, Picker};
use crate::model::emoji::{COLUMNS, Move, Row};
use crate::theme::SeekTheme;

const ROWS_IN_VIEW: f32 = 7.5;
/// Between the message box and what opens above it, and to the window's top.
const GAP: f32 = 8.0;
const CATEGORY_ICONS: [IconName; 9] = [
    IconName::FaceSlightlySmiling,
    IconName::Hand,
    IconName::PawPrint,
    IconName::Coffee,
    IconName::Plane,
    IconName::Trophy,
    IconName::Lightbulb,
    IconName::Heart,
    IconName::Flag,
];

pub fn composer(
    app: &SeekApp,
    input: &Entity<InputState>,
    window: &Window,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement + use<> {
    let theme = &app.theme;
    let emoji = &app.ui.emoji;
    let picker = emoji.picker.as_ref().filter(|open| open.composer == *input);
    let matches = emoji
        .matches
        .as_ref()
        .filter(|open| open.composer == *input);
    let popup = match (picker, matches) {
        (Some(picker), _) => Some(picker_popup(app, picker, window, cx)),
        (None, Some(matches)) => Some(matches_popup(matches, theme, cx)),
        (None, None) => None,
    };
    let field = Input::new(input)
        .bg(theme.colors.surface)
        .suffix(emoji_button(app, input, picker.is_some(), cx));
    let cell = cell_side(theme);
    let box_ = div()
        .relative()
        .w_full()
        .text_size(theme.text.body)
        .child(field)
        .children(popup.map(deferred));
    let box_ = match (picker, matches) {
        (Some(_), _) => with_picker_keys(box_, cell, cx),
        (None, Some(matches)) => with_match_keys(box_, matches.active, cx),
        (None, None) => box_,
    };
    div()
        .flex_none()
        .px(theme.unit * 3.0)
        .pb(theme.unit * 3.0)
        .pt(theme.unit)
        .child(box_)
}

fn cell_side(theme: &SeekTheme) -> Pixels {
    theme.text.title * 1.8
}

fn emoji_button(
    app: &SeekApp,
    input: &Entity<InputState>,
    open: bool,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement + use<> {
    let theme = &app.theme;
    let drawn_at = app.ui.emoji.button.clone();
    let input = input.clone();
    icon_button("emoji-button", IconName::FaceSlightlySmiling, theme)
        .debug_selector(|| "emoji-button".into())
        .relative()
        .when(open, |button| button.text_color(theme.colors.accent))
        .child(
            canvas(move |bounds, _, _| drawn_at.set(bounds), |_, (), _, _| {})
                .absolute()
                .size_full(),
        )
        .on_click(cx.listener(move |app, _, window, cx| {
            app.toggle_emoji_picker(&input, window, cx);
        }))
}

/// The keys go to the message box or the search first, so they're caught on
/// the way there.
fn with_picker_keys(element: Div, cell: Pixels, cx: &mut Context<SeekApp>) -> Div {
    let step = |step: Move| {
        move |app: &mut SeekApp, cx: &mut Context<SeekApp>| {
            app.move_in_emoji_picker(step, cx);
            cx.stop_propagation();
        }
    };
    let (left, right) = (step(Move::Left), step(Move::Right));
    let (up, down) = (step(Move::Up), step(Move::Down));
    element
        .capture_action(cx.listener(move |app, _: &MoveLeft, _, cx| left(app, cx)))
        .capture_action(cx.listener(move |app, _: &MoveRight, _, cx| right(app, cx)))
        .capture_action(cx.listener(move |app, _: &MoveUp, _, cx| up(app, cx)))
        .capture_action(cx.listener(move |app, _: &MoveDown, _, cx| down(app, cx)))
        .capture_action(cx.listener(move |app, _: &IndentInline, window, cx| {
            app.step_emoji_category(false, cell, window, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(move |app, _: &OutdentInline, window, cx| {
            app.step_emoji_category(true, cell, window, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|app, enter: &Enter, window, cx| {
            if let Some(picker) = &app.ui.emoji.picker {
                app.pick_emoji(picker.active, enter.shift, window, cx);
            }
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|app, _: &Escape, window, cx| {
            app.leave_emoji_picker(window, cx);
            cx.stop_propagation();
        }))
}

fn with_match_keys(element: Div, active: usize, cx: &mut Context<SeekApp>) -> Div {
    element
        .capture_action(cx.listener(|app, _: &MoveUp, _, cx| {
            app.move_in_emoji_matches(false, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|app, _: &MoveDown, _, cx| {
            app.move_in_emoji_matches(true, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(move |app, _: &Enter, window, cx| {
            app.pick_emoji_match(active, window, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(move |app, _: &IndentInline, window, cx| {
            app.pick_emoji_match(active, window, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|app, _: &Escape, _, cx| {
            app.dismiss_emoji_matches(cx);
            cx.stop_propagation();
        }))
}

fn popup(id: &'static str, theme: &SeekTheme) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .absolute()
        .bottom(relative(1.0))
        .mb(px(GAP))
        .occlude()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(theme.radius)
        .bg(theme.colors.surface)
        .border_1()
        .border_color(theme.colors.border)
        .shadow_lg()
}

fn highlighted(element: Stateful<Div>, active: bool, theme: &SeekTheme) -> Stateful<Div> {
    let c = theme.colors;
    element
        .rounded(theme.radius)
        .border_1()
        .border_color(transparent_black())
        .when(active, |element| {
            element.bg(c.selection).border_color(c.accent)
        })
}

fn matches_popup(matches: &Matches, theme: &SeekTheme, cx: &mut Context<SeekApp>) -> AnyElement {
    let rows = matches.found.iter().enumerate().map(|(index, found)| {
        let active = index == matches.active;
        let row = div()
            .id(("emoji-match", index))
            .debug_selector(move || format!("emoji-match-{index}"))
            .flex()
            .items_center()
            .gap(theme.unit * 1.5)
            .h(theme.row_height * 0.9)
            .px(theme.unit)
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |app, _: &MouseMoveEvent, _, cx| {
                app.point_at_emoji_match(index, cx);
            }))
            .on_click(cx.listener(move |app, _, window, cx| {
                app.pick_emoji_match(index, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(theme.text.title * 1.2)
                    .text_size(theme.text.title)
                    .child(found.emoji.text),
            )
            .child(code(found, &matches.query, active, theme));
        highlighted(row, active, theme)
    });
    popup("emoji-matches", theme)
        .left_0()
        .w(px(320.0))
        .max_w_full()
        .p(theme.unit)
        .children(rows)
        .into_any_element()
}

/// `:smile:` with the letters typed so far standing out.
fn code(found: &Found, query: &str, active: bool, theme: &SeekTheme) -> impl IntoElement + use<> {
    let c = theme.colors;
    let (before, typed, after) = found
        .code
        .split_once(query)
        .map_or((found.code, "", ""), |(before, after)| {
            (before, query, after)
        });
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(if active { c.text } else { c.text_muted })
        .child(format!(":{before}"))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.text)
                .child(typed.to_owned()),
        )
        .child(format!("{after}:"))
}

fn picker_popup(
    app: &SeekApp,
    picker: &Picker,
    window: &Window,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let theme = &app.theme;
    let c = theme.colors;
    let cell = cell_side(theme);
    let button = app.ui.emoji.button.get();
    let search_height = theme.row_height + theme.unit * 3.0;
    let room = button.top() - px(GAP) * 3.0 - search_height - theme.row_height * 2.0;
    let grid_height = (cell * ROWS_IN_VIEW).min(room).max(cell * 2.0);
    let rows = picker.list.rows.len();
    let grid = if rows == 0 {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(c.text_muted)
            .child("No emoji found")
            .into_any_element()
    } else {
        uniform_list(
            "emoji-rows",
            rows,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                range.map(|row| grid_row(app, row, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&picker.scroll)
        .size_full()
        .into_any_element()
    };
    popup("emoji-picker", theme)
        .right_0()
        .w((cell * COLUMNS + theme.unit * 4.0 + px(2.0))
            .min(window.viewport_size().width - px(GAP) * 2.0))
        .on_mouse_down_out(cx.listener(move |app, event: &MouseDownEvent, _, cx| {
            // The button closes it itself.
            if !app.ui.emoji.button.get().contains(&event.position) {
                app.close_emoji_picker(cx);
            }
        }))
        .child(
            div()
                .flex_none()
                .px(theme.unit * 2.0)
                .pt(theme.unit * 2.0)
                .pb(theme.unit)
                .child(
                    Input::new(&app.inputs.emoji_search)
                        .bg(c.chrome)
                        .prefix(Icon::new(IconName::Search).small().text_color(c.text_muted)),
                ),
        )
        .child(
            div()
                .flex_none()
                .h(grid_height)
                .pl(theme.unit * 2.0)
                .child(grid),
        )
        .child(name_line(picker, theme))
        .child(category_bar(picker, cell, theme, cx))
        .into_any_element()
}

fn grid_row(app: &SeekApp, row: usize, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = &app.theme;
    let cell = cell_side(theme);
    let element = div().h(cell).flex();
    let Some(picker) = &app.ui.emoji.picker else {
        return element.into_any_element();
    };
    match picker.list.rows.get(row) {
        Some(Row::Heading(title)) => element
            .items_end()
            .pb(theme.unit)
            .text_size(theme.text.small)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.colors.text_muted)
            .child(*title)
            .into_any_element(),
        Some(Row::Emoji { first, count }) => element
            .children((*first..first + count).map(|place| {
                let button = div()
                    .id(("emoji", place))
                    .debug_selector(move || format!("emoji-{place}"))
                    .size(cell)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(theme.text.title * 1.2)
                    .cursor_pointer()
                    .on_mouse_move(cx.listener(move |app, _: &MouseMoveEvent, _, cx| {
                        app.point_at_emoji(place, cx);
                    }))
                    .on_click(cx.listener(move |app, event: &ClickEvent, window, cx| {
                        app.pick_emoji(place, event.modifiers().shift, window, cx);
                    }))
                    .child(picker.list.shown[place].text);
                highlighted(button, place == picker.active, theme)
            }))
            .into_any_element(),
        None => element.into_any_element(),
    }
}

fn name_line(picker: &Picker, theme: &SeekTheme) -> impl IntoElement + use<> {
    let c = theme.colors;
    let emoji = picker.highlighted();
    let name = emoji.map(|emoji| {
        let mut letters = emoji.name.chars();
        let first = letters.next().map(char::to_uppercase);
        first
            .into_iter()
            .flatten()
            .chain(letters)
            .collect::<String>()
    });
    div()
        .flex_none()
        .h(theme.row_height)
        .px(theme.unit * 2.0)
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.unit * 2.0)
        .bg(c.chrome)
        .border_t_1()
        .border_color(c.border)
        .text_size(theme.text.small)
        .children(name.map(|name| div().min_w_0().truncate().child(name)))
        .children(emoji.map(|emoji| {
            div()
                .min_w_0()
                .truncate()
                .text_color(c.text_muted)
                .child(format!(":{}:", emoji.code()))
        }))
}

fn category_bar(
    picker: &Picker,
    cell: Pixels,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> impl IntoElement + use<> {
    let c = theme.colors;
    let current = picker.category(cell);
    let recent = picker.has_recent().then_some(IconName::Clock);
    let icons = recent.into_iter().chain(CATEGORY_ICONS);
    div()
        .flex_none()
        .h(theme.row_height)
        .px(theme.unit * 2.0)
        .flex()
        .bg(c.chrome)
        .border_t_1()
        .border_color(c.border)
        .children(icons.enumerate().map(|(index, icon)| {
            let active = current == Some(index);
            div()
                .id(("emoji-category", index))
                .debug_selector(move || format!("emoji-category-{index}"))
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(if active { c.text } else { c.text_muted })
                .hover(move |style| style.text_color(c.text))
                .on_click(cx.listener(move |app, _, window, cx| {
                    app.show_emoji_category(index, window, cx);
                }))
                .child(Icon::new(icon).size(theme.text.large))
                .when(active, |button| {
                    button.child(
                        div()
                            .absolute()
                            .top(px(-1.0))
                            .left_0()
                            .right_0()
                            .h(px(2.0))
                            .bg(c.accent),
                    )
                })
        }))
}
