//! The right-click menu, drawn above everything at the pointer.

use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    anchored, deferred, div, px,
};

use crate::app::SeekApp;

pub fn context_menu(app: &SeekApp, cx: &mut Context<SeekApp>) -> Option<impl IntoElement> {
    let menu = app.ui.context_menu.as_ref()?;
    let theme = &app.theme;
    let c = theme.colors;
    let items = menu.actions.iter().enumerate().map(|(index, action)| {
        let action = action.clone();
        div()
            .id(("menu-item", index))
            .px(theme.unit * 1.5)
            .py(theme.unit)
            .rounded(px(4.0))
            .text_size(theme.text.body)
            .text_color(c.text)
            .cursor_pointer()
            .hover(move |style| style.bg(c.accent).text_color(c.accent_text))
            .child(action.label())
            .on_click(cx.listener(move |app, _, _, cx| app.run_menu_action(action.clone(), cx)))
    });
    Some(deferred(
        anchored().position(menu.position).snap_to_window().child(
            div()
                .id("context-menu")
                .occlude()
                .min_w(px(180.0))
                .p(px(6.0))
                .flex()
                .flex_col()
                .rounded(theme.radius)
                .bg(c.surface)
                .border_1()
                .border_color(c.border)
                .shadow_lg()
                .on_mouse_down_out(cx.listener(|app, _, _, cx| {
                    app.ui.context_menu = None;
                    cx.notify();
                }))
                .children(items),
        ),
    ))
}
