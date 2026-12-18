//! Settings, laid out like Discord's: pages in the sidebar, the page's
//! controls in the content pane. Every change is saved and applied at once.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::Icon;
use gpui_component::slider::Slider;
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use slsk_config::settings::{Density, Settings};
use slsk_config::theme::{Color, Theme};
use slsk_core::api::Command;

use super::{header, sidebar_body};
use crate::app::{SeekApp, SettingsPage};
use crate::components::avatar::avatar;
use crate::components::button::{Variant, button};
use crate::components::list_item::{section_label, sidebar_item};
use crate::components::text_field::labelled_field;
use crate::model::settings_form::Field;
use crate::model::status::{connection_label, port_label};
use crate::platform::{pick_folders, reveal_in_finder};
use crate::theme::{SeekTheme, hsla};

const ACCENT_PRESETS: [(&str, &str); 9] = [
    ("Blurple", "#5865f2"),
    ("Green", "#23a55a"),
    ("Yellow", "#f0b232"),
    ("Orange", "#e8590c"),
    ("Red", "#f23f43"),
    ("Fuchsia", "#eb459e"),
    ("Purple", "#9b59b6"),
    ("Teal", "#1abc9c"),
    ("Sky", "#3ba5e8"),
];

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let item = |page: SettingsPage, cx: &mut Context<SeekApp>| {
        sidebar_item(
            ("settings-page", page as usize),
            app.ui.settings_page == page,
            &theme,
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.ui.settings_page = page;
            cx.notify();
        }))
        .child(page.title())
    };
    let user_pages = [
        SettingsPage::Account,
        SettingsPage::Network,
        SettingsPage::Shares,
        SettingsPage::Downloads,
        SettingsPage::Limits,
    ]
    .map(|page| item(page, cx));
    let appearance = item(SettingsPage::Appearance, cx);
    let log_out = sidebar_item("log-out", false, &theme)
        .text_color(theme.colors.danger)
        .on_click(cx.listener(|app, _, _, cx| app.disconnect(cx)))
        .child(div().flex_1().child("Log Out"))
        .child(Icon::new(IconName::LogOut).size(theme.text.body));
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Settings", app))
        .child(
            sidebar_body("settings-pages", app)
                .child(section_label("User settings", &theme))
                .children(user_pages)
                .child(section_label("App settings", &theme))
                .child(appearance)
                .child(div().h(theme.unit * 2.0))
                .child(
                    div()
                        .h(px(1.0))
                        .mx(theme.unit * 1.5)
                        .bg(theme.colors.border),
                )
                .child(div().h(theme.unit * 2.0))
                .child(log_out),
        )
        .into_any_element()
}

pub fn content(app: &mut SeekApp, window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let page = app.ui.settings_page;
    let body = match page {
        SettingsPage::Account => account(app, cx),
        SettingsPage::Network => network(app, cx),
        SettingsPage::Shares => shares(app, window, cx),
        SettingsPage::Downloads => downloads(app, window, cx),
        SettingsPage::Limits => limits(app),
        SettingsPage::Appearance => appearance(app, cx),
    };
    div()
        .id("settings-page")
        .flex()
        .flex_col()
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(theme.gap * 2.0)
                .max_w(px(740.0))
                .px(theme.unit * 8.0)
                .pt(px(60.0))
                .pb(theme.unit * 10.0)
                .child(
                    div()
                        .text_size(theme.text.title)
                        .font_weight(FontWeight::BOLD)
                        .child(page.title()),
                )
                .child(body),
        )
        .into_any_element()
}

/// A titled block of controls, separated from the next by a rule.
fn group(title: &str, theme: &SeekTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme.gap)
        .pb(theme.gap * 2.0)
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .text_size(theme.text.small)
                .font_weight(FontWeight::BOLD)
                .text_color(theme.colors.text_muted)
                .child(title.to_uppercase()),
        )
}

fn note(text: impl Into<String>, theme: &SeekTheme) -> impl IntoElement {
    div()
        .text_size(theme.text.small)
        .text_color(theme.colors.text_muted)
        .child(text.into())
}

fn field(app: &SeekApp, label: &str, field: Field, hint: Option<&str>) -> impl IntoElement {
    let error = app.ui.form_errors.get(&field).map(String::as_str);
    labelled_field(
        label,
        app.inputs.settings_field(field),
        hint,
        error,
        &app.theme,
    )
}

fn account(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let username = app.settings().account.username;
    let card = div()
        .flex()
        .items_center()
        .gap(theme.unit * 3.0)
        .p(theme.unit * 4.0)
        .rounded(theme.radius * 1.5)
        .bg(c.sidebar)
        .child(avatar(&username, px(64.0)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(theme.unit)
                .child(
                    div()
                        .text_size(theme.text.large)
                        .font_weight(FontWeight::BOLD)
                        .child(username.clone()),
                )
                .child(note(connection_label(&app.state.connection), &theme)),
        )
        .child(
            button("account-log-out", "Log Out", Variant::Danger, &theme)
                .on_click(cx.listener(|app, _, _, cx| app.disconnect(cx))),
        );
    let forget = group("Password", &theme)
        .child(note(
            "Your password is kept in the macOS keychain, never in the settings file.",
            &theme,
        ))
        .child(
            div().flex().child(
                button(
                    "forget-password",
                    "Forget saved password",
                    Variant::Secondary,
                    &theme,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    let user = app.settings().account.username;
                    if let Err(error) = app.credentials.delete_password(&user) {
                        app.state.apply(&slsk_core::api::Event::Notice {
                            level: slsk_core::api::NoticeLevel::Warning,
                            text: error.to_string(),
                        });
                    }
                    cx.notify();
                })),
            ),
        );
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(card)
        .child(forget)
        .into_any_element()
}

fn switch_row(
    id: &'static str,
    label: &str,
    detail: &str,
    checked: bool,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
    edit: impl Fn(&mut Settings, bool) + 'static,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(theme.unit * 4.0)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(2.0))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(label.to_owned()),
                )
                .child(note(detail, theme)),
        )
        .child(Switch::new(id).checked(checked).on_click(cx.listener(
            move |app, checked: &bool, window, cx| {
                let checked = *checked;
                app.update_settings(|settings| edit(settings, checked), window, cx);
            },
        )))
}

fn network(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let settings = app.settings();
    let server = group("Server", &theme)
        .child(field(app, "Address", Field::ServerHost, None))
        .child(field(app, "Port", Field::ServerPort, None));
    let listening = group("Incoming connections", &theme)
        .child(field(
            app,
            "Listening port",
            Field::ListenPort,
            Some("Other users connect to you on this port. Changes apply after reconnecting."),
        ))
        .child(switch_row(
            "port-mapping",
            "Open the port on my router",
            "Uses UPnP or NAT-PMP so others can reach you.",
            settings.network.port_mapping,
            &theme,
            cx,
            |settings, on| settings.network.port_mapping = on,
        ))
        .child(note(port_label(&app.state.port), &theme));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(server)
        .child(listening)
        .into_any_element()
}

fn folder_row(id: (&'static str, usize), path: &str, theme: &SeekTheme) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.unit * 2.0)
        .h(theme.row_height * 1.2)
        .px(theme.unit * 2.0)
        .rounded(theme.radius)
        .bg(theme.colors.sidebar)
        .child(
            Icon::new(IconName::Folder)
                .size(theme.text.large)
                .text_color(theme.colors.text_muted),
        )
        .child(div().flex_1().truncate().child(path.to_owned()))
}

fn shares(app: &mut SeekApp, _window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let settings = app.settings();
    let summary = match app.state.shared {
        Some((folders, files)) => format!("{files} files in {folders} folders are shared."),
        None => "Your shares haven't been scanned yet.".to_owned(),
    };
    let rows = settings
        .shares
        .folders
        .iter()
        .enumerate()
        .map(|(index, folder)| {
            let remove = folder.clone();
            folder_row(("share", index), &folder.display().to_string(), &theme).child(
                button(("unshare", index), "Remove", Variant::Ghost, &theme).on_click(cx.listener(
                    move |app, _, window, cx| {
                        let remove = remove.clone();
                        app.update_settings(
                            |settings| settings.shares.folders.retain(|f| *f != remove),
                            window,
                            cx,
                        );
                    },
                )),
            )
        });
    let folders = group("Shared folders", &theme)
        .child(note(summary, &theme))
        .children(rows)
        .child(
            div()
                .flex()
                .gap(theme.unit * 2.0)
                .child(
                    button("add-share", "Add folders…", Variant::Primary, &theme).on_click(
                        cx.listener(|_, _, window, cx| {
                            let picked = pick_folders(cx, true, "Share");
                            cx.spawn_in(window, async move |this, cx| {
                                let Some(paths) = picked.await else { return };
                                let _ = this.update_in(cx, |app, window, cx| {
                                    app.update_settings(
                                        |settings| {
                                            for path in paths {
                                                if !settings.shares.folders.contains(&path) {
                                                    settings.shares.folders.push(path);
                                                }
                                            }
                                        },
                                        window,
                                        cx,
                                    );
                                    app.client.send(Command::RescanShares);
                                });
                            })
                            .detach();
                        }),
                    ),
                )
                .child(
                    button("rescan", "Rescan now", Variant::Secondary, &theme).on_click(
                        cx.listener(|app, _, _, _| app.client.send(Command::RescanShares)),
                    ),
                ),
        );
    let scanning = group("Scanning", &theme).child(switch_row(
        "rescan-on-start",
        "Rescan when Seek starts",
        "Picks up files you added while Seek was closed.",
        settings.shares.rescan_on_start,
        &theme,
        cx,
        |settings, on| settings.shares.rescan_on_start = on,
    ));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(folders)
        .child(scanning)
        .into_any_element()
}

fn choose_folder(
    id: &'static str,
    current: &Path,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
    store: fn(&mut Settings, PathBuf),
) -> impl IntoElement {
    let reveal = current.to_path_buf();
    folder_row((id, 0), &current.display().to_string(), theme)
        .child(
            button((id, 1_usize), "Show", Variant::Ghost, theme)
                .on_click(move |_, _, cx| reveal_in_finder(&reveal, cx)),
        )
        .child(
            button((id, 2_usize), "Change…", Variant::Secondary, theme).on_click(cx.listener(
                move |_, _, window, cx| {
                    let picked = pick_folders(cx, false, "Choose");
                    cx.spawn_in(window, async move |this, cx| {
                        let Some(path) = picked.await.and_then(|paths| paths.into_iter().next())
                        else {
                            return;
                        };
                        let _ = this.update_in(cx, |app, window, cx| {
                            app.update_settings(|settings| store(settings, path), window, cx);
                        });
                    })
                    .detach();
                },
            )),
        )
}

fn downloads(app: &mut SeekApp, _window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let settings = app.settings();
    let folders = group("Folders", &theme)
        .child(note("Finished downloads", &theme))
        .child(choose_folder(
            "download-folder",
            &settings.downloads.folder,
            &theme,
            cx,
            |settings, path| settings.downloads.folder = path,
        ))
        .child(note("Downloads in progress", &theme))
        .child(choose_folder(
            "incomplete-folder",
            &settings.downloads.incomplete_folder,
            &theme,
            cx,
            |settings, path| settings.downloads.incomplete_folder = path,
        ));
    let layout = group("Layout", &theme).child(switch_row(
        "per-user-folders",
        "A folder per user",
        "Keeps each user's downloads in a folder named after them.",
        settings.downloads.per_user_folders,
        &theme,
        cx,
        |settings, on| settings.downloads.per_user_folders = on,
    ));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(folders)
        .child(layout)
        .into_any_element()
}

fn limits(app: &mut SeekApp) -> AnyElement {
    let theme = app.theme.clone();
    let uploads = group("Uploads", &theme)
        .child(field(
            app,
            "Upload slots",
            Field::UploadSlots,
            Some("How many people can download from you at once."),
        ))
        .child(field(
            app,
            "Upload speed limit (KiB/s)",
            Field::MaxUploadKibS,
            Some("Leave empty for no limit."),
        ))
        .child(field(
            app,
            "Queued files per user",
            Field::MaxQueuedFiles,
            None,
        ));
    let downloads = group("Downloads", &theme).child(field(
        app,
        "Download speed limit (KiB/s)",
        Field::MaxDownloadKibS,
        Some("Leave empty for no limit."),
    ));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(uploads)
        .child(downloads)
        .into_any_element()
}

/// A small mock of the app in a theme's colours, so themes can be compared
/// at a glance.
fn theme_card(
    index: usize,
    theme_option: &Theme,
    selected: bool,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
) -> AnyElement {
    let p = theme_option.palette;
    let id = theme_option.id.clone();
    let line =
        |width: f32, color: Color| div().h(px(6.0)).w(px(width)).rounded_full().bg(hsla(color));
    let preview = div()
        .flex()
        .h(px(96.0))
        .rounded(theme.radius)
        .overflow_hidden()
        .border_1()
        .border_color(hsla(p.border))
        .child(div().w(px(14.0)).h_full().bg(hsla(p.border)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .w(px(42.0))
                .h_full()
                .p(px(6.0))
                .bg(hsla(p.sidebar))
                .child(line(26.0, p.text_muted))
                .child(div().h(px(8.0)).rounded(px(3.0)).bg(hsla(p.selection)))
                .child(line(22.0, p.text_muted)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(7.0))
                .p(px(8.0))
                .bg(hsla(p.background))
                .child(
                    div()
                        .flex()
                        .gap(px(5.0))
                        .items_center()
                        .child(div().size(px(14.0)).rounded_full().bg(hsla(p.accent)))
                        .child(line(40.0, p.text)),
                )
                .child(line(70.0, p.text_muted))
                .child(div().flex_1())
                .child(div().h(px(14.0)).rounded(px(4.0)).bg(hsla(p.surface))),
        );
    let c = theme.colors;
    div()
        .id(("theme-card", index))
        .flex()
        .flex_col()
        .gap(theme.unit)
        .w(px(168.0))
        .p(px(6.0))
        .rounded(theme.radius * 1.4)
        .border_2()
        .border_color(if selected {
            c.accent
        } else {
            gpui::transparent_black()
        })
        .cursor_pointer()
        .hover(move |style| style.bg(c.surface_hover.opacity(0.5)))
        .on_click(cx.listener(move |app, _, window, cx| {
            let id = id.clone();
            app.update_settings(|settings| settings.appearance.theme = id, window, cx);
        }))
        .child(preview)
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.unit)
                .px(px(2.0))
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::MEDIUM)
                        .child(theme_option.name.clone()),
                )
                .children((!theme_option.builtin).then(|| note("custom", theme))),
        )
        .into_any_element()
}

fn appearance(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let settings = app.settings();
    let current_theme = settings.appearance.theme.clone();
    let themes: Vec<Theme> = app.library.themes().to_vec();
    let cards = themes
        .iter()
        .enumerate()
        .map(|(index, option)| theme_card(index, option, option.id == current_theme, &theme, cx))
        .collect::<Vec<_>>();
    let theme_group = group("Theme", &theme)
        .child(div().flex().flex_wrap().gap(theme.gap).children(cards))
        .child(note(
            "Add your own themes as TOML files in the themes folder; Seek picks up changes while it runs.",
            &theme,
        ));

    let accent = settings.appearance.accent;
    let swatch = |index: usize, color: Option<Color>, label: &str, cx: &mut Context<SeekApp>| {
        let selected = accent == color;
        let fill = color.map_or(c.surface, hsla);
        div()
            .id(("accent", index))
            .flex()
            .items_center()
            .justify_center()
            .size(px(36.0))
            .rounded_full()
            .bg(fill)
            .border_2()
            .border_color(if selected {
                c.text
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .text_size(theme.text.small)
            .text_color(c.text_muted)
            .when(color.is_none(), |swatch| swatch.child(label.to_owned()))
            .on_click(cx.listener(move |app, _, window, cx| {
                app.update_settings(|settings| settings.appearance.accent = color, window, cx);
            }))
    };
    let mut swatches = vec![swatch(0, None, "Aa", cx).into_any_element()];
    for (index, (name, hex)) in ACCENT_PRESETS.iter().enumerate() {
        let color = Color::parse(hex).ok();
        swatches.push(swatch(index + 1, color, name, cx).into_any_element());
    }
    let accent_group = group("Accent colour", &theme)
        .child(div().flex().flex_wrap().items_center().gap(theme.unit * 2.0).children(swatches))
        .child(note(
            "The first circle keeps the theme's own accent. Or type a colour like #ff7a59 and press Enter:",
            &theme,
        ))
        .child(div().w(px(180.0)).child(crate::components::text_field::text_field(&app.inputs.accent_hex, &theme)));

    let density = settings.appearance.density;
    let density_options = [
        (Density::Compact, "Compact"),
        (Density::Cozy, "Cozy"),
        (Density::Roomy, "Roomy"),
    ]
    .map(|(option, label)| {
        let selected = density == option;
        div()
            .id(("density", option as usize))
            .flex_1()
            .flex()
            .justify_center()
            .py(theme.unit * 1.5)
            .rounded(theme.radius)
            .cursor_pointer()
            .bg(if selected {
                c.accent
            } else {
                gpui::transparent_black()
            })
            .text_color(if selected {
                c.accent_text
            } else {
                c.text_muted
            })
            .hover(move |style| {
                if selected {
                    style
                } else {
                    style.bg(c.surface_hover)
                }
            })
            .on_click(cx.listener(move |app, _, window, cx| {
                app.update_settings(|settings| settings.appearance.density = option, window, cx);
            }))
            .child(label)
    });
    let density_group = group("Density", &theme).child(
        div()
            .flex()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded(theme.radius * 1.3)
            .bg(c.sidebar)
            .children(density_options),
    );

    let scale = settings.appearance.font_scale;
    let text_group = group("Text size", &theme)
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.unit * 3.0)
                .child(note("A", &theme))
                .child(div().flex_1().child(Slider::new(&app.inputs.font_scale)))
                .child(div().text_size(theme.text.large).child("A"))
                .child(
                    div()
                        .w(px(48.0))
                        .text_color(c.text_muted)
                        .child(format!("{:.0}%", scale * 100.0)),
                ),
        )
        .child(
            div()
                .p(theme.unit * 3.0)
                .rounded(theme.radius)
                .bg(c.sidebar)
                .flex()
                .gap(theme.unit * 2.0)
                .child(avatar("seek", theme.text.body * 2.8))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child("seek"))
                        .child("This is how messages and lists look at this size."),
                ),
        );

    let motion_group = group("Motion", &theme).child(switch_row(
        "reduce-motion",
        "Reduce motion",
        "Turns off pulsing and other animations.",
        settings.appearance.reduce_motion,
        &theme,
        cx,
        |settings, on| settings.appearance.reduce_motion = on,
    ));

    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(theme_group)
        .child(accent_group)
        .child(density_group)
        .child(text_group)
        .child(motion_group)
        .into_any_element()
}
