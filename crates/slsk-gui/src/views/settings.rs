//! Settings: pages in the list pane, the page's controls beside it. Every
//! change is saved and applied at once.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::Icon;
use gpui_component::slider::Slider;
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use slsk_config::paths::Paths;
use slsk_config::settings::{BrowsePermission, Contrast, Corners, Density, Font, Settings};
use slsk_config::theme::{Color, Theme};
use slsk_core::api::{Command, PortCheck};
use slsk_update::build::{BuildInfo, Channel};

use super::{header, sidebar_body};
use crate::app::{SeekApp, SettingsPage, UpdateStatus};
use crate::components::badge::dot;
use crate::components::button::{Variant, button};
use crate::components::deck::tone_color;
use crate::components::list_item::sidebar_item;
use crate::components::text_field::{labelled_field, text_field};
use crate::model::settings_form::{Field, FieldSize, effective_download_folders};
use crate::model::status::{connection_label, port_label, port_report};
use crate::platform::{pick_folders, reveal_in_finder};
use crate::theme::{SeekTheme, hsla};

const REMOTE_FOLDERS: &str =
    "These folders are on the machine seekd runs on, so they can't be picked from here.";

const ACCENT_PRESETS: [(&str, &str); 8] = [
    ("Amber", "#f2b33d"),
    ("Tangerine", "#f08a4b"),
    ("Coral", "#f07a72"),
    ("Rose", "#ef7fae"),
    ("Lilac", "#b59cf5"),
    ("Sky", "#6cb8f0"),
    ("Teal", "#4fc6b5"),
    ("Lime", "#a5cf5a"),
];

pub fn sidebar(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let pages = SettingsPage::ALL.map(|page| {
        sidebar_item(
            ("settings-page", page as usize),
            app.ui.settings_page == page,
            &theme,
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            app.ui.settings_page = page;
            app.ui.confirm_log_out = false;
            cx.notify();
        }))
        .child(page.title())
    });
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(header("Settings", app))
        .child(sidebar_body("settings-pages", app).children(pages))
        .into_any_element()
}

pub fn content(app: &mut SeekApp, window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let page = app.ui.settings_page;
    let body = match page {
        SettingsPage::Servers => servers(app, cx),
        SettingsPage::Account => account(app, cx),
        SettingsPage::Network => network(app, cx),
        SettingsPage::Shares => shares(app, window, cx),
        SettingsPage::Downloads => downloads(app, window, cx),
        SettingsPage::Limits => limits(app),
        SettingsPage::Notifications => notifications(app, cx),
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
                .pt(theme.unit * 8.0)
                .pb(theme.unit * 10.0)
                .child(
                    div()
                        .text_size(theme.text.title)
                        .font_weight(FontWeight::SEMIBOLD)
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
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.colors.text)
                .child(title.to_owned()),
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
    let width = match field.size() {
        FieldSize::Number => px(120.0),
        FieldSize::Text => px(360.0),
    };
    let input = div()
        .debug_selector(move || format!("settings-field-{field:?}"))
        .child(text_field(app.inputs.settings_field(field), &app.theme));
    labelled_field(label, input, width, hint, error, &app.theme)
}

/// Leaving the server and logging it out of Soulseek are easy to mix up,
/// and the second stops it for everyone who uses it, so that one asks.
fn connected_server(app: &SeekApp, name: &str, cx: &mut Context<SeekApp>) -> Div {
    let theme = &app.theme;
    let row = || div().flex().flex_wrap().gap(theme.unit * 2.0);
    let column = group(&format!("Connected to {name}"), theme)
        .child(note(
            format!("Disconnect to run Seek on this computer again. {name} keeps running."),
            theme,
        ))
        .child(
            row()
                .child(
                    button("server-disconnect", "Disconnect", Variant::Secondary, theme)
                        .debug_selector(|| "server-disconnect".into())
                        .on_click(cx.listener(|app, _, _, cx| app.switch_server(None, cx))),
                )
                .when(!app.ui.confirm_log_out, |row| {
                    row.child(
                        button(
                            "server-log-out",
                            format!("Log {name} out of Soulseek…"),
                            Variant::Ghost,
                            theme,
                        )
                        .debug_selector(|| "server-log-out".into())
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.ui.confirm_log_out = true;
                            cx.notify();
                        })),
                    )
                }),
        );
    if !app.ui.confirm_log_out {
        return column;
    }
    column
        .child(note(
            format!(
                "Log {name} out of Soulseek? Its searches and downloads stop for everyone who uses it, until someone logs it in again."
            ),
            theme,
        ))
        .child(
            row()
                .child(
                    button("log-out-confirm", "Log out", Variant::Danger, theme)
                        .debug_selector(|| "log-out-confirm".into())
                        .on_click(cx.listener(|app, _, _, cx| app.disconnect(cx))),
                )
                .child(
                    button("log-out-cancel", "Cancel", Variant::Ghost, theme)
                        .debug_selector(|| "log-out-cancel".into())
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.ui.confirm_log_out = false;
                            cx.notify();
                        })),
                ),
        )
}

fn account(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let c = theme.colors;
    let username = app.settings().account.username;
    let server = app.current_server_name();
    let card = div()
        .flex()
        .items_center()
        .gap(theme.unit * 3.0)
        .p(theme.unit * 4.0)
        .rounded(theme.radius * 1.5)
        .bg(c.chrome)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(theme.unit)
                .child(
                    div()
                        .text_size(theme.text.large)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.name_color(&username))
                        .child(username.clone()),
                )
                .child(note(connection_label(&app.state.connection), &theme)),
        )
        .when(server.is_none(), |card| {
            card.child(
                button("account-log-out", "Log out", Variant::Danger, &theme)
                    .debug_selector(|| "account-log-out".into())
                    .on_click(cx.listener(|app, _, _, cx| app.disconnect(cx))),
            )
        });
    let connected = server.map(|name| connected_server(app, &name, cx));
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
    let updates = group("Updates", &theme).child(switch_row(
        "check-for-updates",
        "Check for updates at start",
        "Installs a newer release in the background; it runs the next time Seek starts.",
        app.settings().updates.check_on_start,
        &theme,
        cx,
        |settings, on| settings.updates.check_on_start = on,
    ));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(card)
        .children(connected)
        .child(forget)
        .when(!app.remote, |column| column.child(updates))
        .child(version(app, cx))
        .into_any_element()
}

fn version(app: &SeekApp, cx: &mut Context<SeekApp>) -> impl IntoElement {
    let theme = &app.theme;
    let row = div().flex().gap(theme.unit);
    let row = match BuildInfo::from_env() {
        Some(build) if build.channel == Channel::Stable => row.child(build.version),
        Some(build) => {
            let short = build.short_commit().to_owned();
            let row = row.child("Latest build");
            match build.commit_url() {
                Some(url) => row.child(
                    div()
                        .id("version-commit")
                        .cursor_pointer()
                        .text_color(theme.colors.accent)
                        .hover(gpui::Styled::underline)
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .child(short),
                ),
                None => row,
            }
        }
        None => row.child("Development build"),
    };
    let checking = app.ui.update_status == Some(UpdateStatus::Checking);
    let label = if checking {
        "Checking…"
    } else {
        "Check for updates"
    };
    let status = app
        .ui
        .update_status
        .as_ref()
        .and_then(|status| match status {
            UpdateStatus::Checking => None,
            UpdateStatus::UpToDate => Some("Seek is up to date.".to_owned()),
            UpdateStatus::Installed(version) => {
                Some(format!("Seek {version} is installed and starts next time."))
            }
            UpdateStatus::Failed(error) => Some(error.clone()),
            UpdateStatus::Unavailable => Some(
                "This copy of Seek wasn't installed from a release, so it can't update itself."
                    .to_owned(),
            ),
        });
    group("Version", theme)
        .child(row)
        .child(
            div().flex().child(
                button("check-for-updates-now", label, Variant::Secondary, theme).when(
                    !checking,
                    |button| {
                        button.on_click(cx.listener(|app, _, _, cx| app.check_for_update_now(cx)))
                    },
                ),
            ),
        )
        .children(status.map(|text| note(text, theme)))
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

/// A `seekd` that can't check the port never reports a check, so it gets no
/// button either.
fn port_status(app: &SeekApp, theme: &SeekTheme, cx: &mut Context<SeekApp>) -> AnyElement {
    let Some(check) = &app.state.port_check else {
        return note(port_label(&app.state.port, None), theme).into_any_element();
    };
    let report = port_report(&app.state.port, check, &jiff::tz::TimeZone::system());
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
                        .flex()
                        .items_center()
                        .gap(theme.unit * 2.0)
                        .child(dot(tone_color(report.tone, theme), px(8.0)))
                        .child(report.headline),
                )
                .child(note(report.detail, theme)),
        )
        .when(*check != PortCheck::Checking, |row| {
            row.child(
                button("check-port", "Check again", Variant::Secondary, theme)
                    .debug_selector(|| "check-port".into())
                    .on_click(cx.listener(|app, _, _, _| app.client.send(Command::CheckPort))),
            )
        })
        .into_any_element()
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
            Some("Other users connect to you on this port. Changes apply right away."),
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
        .child(port_status(app, &theme, cx));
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
        .bg(theme.colors.chrome)
        .child(
            Icon::new(IconName::Folder)
                .size(theme.text.large)
                .text_color(theme.colors.text_muted),
        )
        .child(div().flex_1().truncate().child(path.to_owned()))
}

fn server_row(
    id: (&'static str, usize),
    name: &str,
    detail: &str,
    in_use: bool,
    theme: &SeekTheme,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(theme.unit * 2.0)
        .min_h(theme.row_height * 1.4)
        .px(theme.unit * 2.0)
        .rounded(theme.radius)
        .bg(theme.colors.chrome)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .overflow_hidden()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(name.to_owned()),
                )
                .child(
                    div()
                        .text_size(theme.text.small)
                        .text_color(theme.colors.text_muted)
                        .truncate()
                        .child(detail.to_owned()),
                ),
        )
        .when(in_use, |row| {
            row.child(
                div()
                    .text_size(theme.text.small)
                    .text_color(theme.colors.success)
                    .child("In use"),
            )
        })
}

/// This computer and the `seekd` servers this app was paired with.
/// Switching starts Seek again attached to the one chosen.
fn servers(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let Some(saved) = app.servers.clone() else {
        return note("This copy of Seek can't switch servers.", &theme).into_any_element();
    };
    let current = app.current_server.clone();
    let local_in_use = current.is_none();
    let local = server_row(
        ("server", 0),
        "This computer",
        "Seek runs here and keeps its downloads in this computer's folders.",
        local_in_use,
        &theme,
    )
    .when(!local_in_use, |row| {
        row.child(
            button(
                ("use-server", 0_usize),
                "Switch",
                Variant::Secondary,
                &theme,
            )
            .on_click(cx.listener(|app, _, _, cx| app.switch_server(None, cx))),
        )
    });
    let rows = saved.iter().enumerate().map(|(index, server)| {
        let in_use = current.as_deref() == Some(server.url.as_str());
        let use_it = server.clone();
        let forget = server.clone();
        server_row(
            ("server", index + 1),
            &server.name,
            &server.url,
            in_use,
            &theme,
        )
        .when(!in_use, |row| {
            row.child(
                button(
                    ("use-server", index + 1),
                    "Switch",
                    Variant::Secondary,
                    &theme,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.switch_server(Some(&use_it), cx);
                })),
            )
        })
        .child(
            button(("forget-server", index), "Forget", Variant::Ghost, &theme)
                .on_click(cx.listener(move |app, _, _, cx| app.forget_server(&forget, cx))),
        )
    });
    let list = group("Run Seek on", &theme)
        .child(note(
            "Switching starts Seek again. Downloads keep running wherever they were started.",
            &theme,
        ))
        .child(local)
        .children(rows);
    let add = div().flex().child(
        button(
            "add-server",
            "Connect to a server…",
            Variant::Secondary,
            &theme,
        )
        .debug_selector(|| "settings-add-server".into())
        .on_click(cx.listener(|app, _, window, cx| app.open_connect(None, window, cx))),
    );
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(list)
        .child(add)
        .into_any_element()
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
    let mut actions = div().flex().gap(theme.unit * 2.0);
    if !app.remote {
        actions = actions.child(
            button("add-share", "Add folders…", Variant::Primary, &theme).on_click(cx.listener(
                |_, _, window, cx| {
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
                },
            )),
        );
    }
    actions = actions.child(
        button("rescan", "Rescan now", Variant::Secondary, &theme)
            .on_click(cx.listener(|app, _, _, _| app.client.send(Command::RescanShares))),
    );
    let mut folders = group("Shared folders", &theme).child(note(summary, &theme));
    if app.remote {
        folders = folders.child(note(REMOTE_FOLDERS.to_owned(), &theme));
    }
    let folders = folders.children(rows).child(actions);
    let browsing = group("Who may browse your shares", &theme)
        .child(segmented(
            "browsable-by",
            &[
                (BrowsePermission::Everyone, "Everyone"),
                (BrowsePermission::Buddies, "Buddies only"),
                (BrowsePermission::Nobody, "Nobody"),
            ],
            &settings.shares.browsable_by,
            &theme,
            cx,
            |settings, who| settings.shares.browsable_by = who,
        ))
        .child(note(
            "Others get an empty list. They can still find single files by searching and download those.",
            &theme,
        ));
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
        .child(browsing)
        .child(scanning)
        .into_any_element()
}

fn notifications(app: &mut SeekApp, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let wanted = app.settings().notifications;
    let notify = group("Notify me when", &theme)
        .child(note(
            "Notifications show when Seek isn't in front, or shows something else.",
            &theme,
        ))
        .child(switch_row(
            "notify-private-messages",
            "Someone sends me a private message",
            "Unless that conversation is open.",
            wanted.private_messages,
            &theme,
            cx,
            |settings, on| settings.notifications.private_messages = on,
        ))
        .child(switch_row(
            "notify-mentions",
            "Someone says my username in a room",
            "Your name on its own, in any case.",
            wanted.mentions,
            &theme,
            cx,
            |settings, on| settings.notifications.mentions = on,
        ))
        .child(switch_row(
            "notify-browses",
            "Someone browses my shares",
            "Once a minute per user, also when they weren't allowed to.",
            wanted.browses,
            &theme,
            cx,
            |settings, on| settings.notifications.browses = on,
        ))
        .child(switch_row(
            "notify-downloads",
            "My downloads finish or fail",
            "Once per folder, when its last file is done.",
            wanted.downloads,
            &theme,
            cx,
            |settings, on| settings.notifications.downloads = on,
        ))
        .child(switch_row(
            "notify-uploads",
            "Someone queues files from me",
            "Once until their downloads are done.",
            wanted.uploads,
            &theme,
            cx,
            |settings, on| settings.notifications.uploads = on,
        ));
    div()
        .flex()
        .flex_col()
        .gap(theme.gap * 2.0)
        .child(notify)
        .into_any_element()
}

fn choose_folder(
    id: &'static str,
    current: &Path,
    theme: &SeekTheme,
    remote: bool,
    cx: &mut Context<SeekApp>,
    store: fn(&mut Settings, PathBuf),
) -> AnyElement {
    let row = folder_row((id, 0), &current.display().to_string(), theme);
    if remote {
        return row.into_any_element();
    }
    let reveal = current.to_path_buf();
    row.child(
        button((id, 1_usize), "Show", Variant::Ghost, theme)
            .on_click(move |_, _, cx| reveal_in_finder(&reveal, cx)),
    )
    .child(
        button((id, 2_usize), "Change…", Variant::Secondary, theme).on_click(cx.listener(
            move |_, _, window, cx| {
                let picked = pick_folders(cx, false, "Choose");
                cx.spawn_in(window, async move |this, cx| {
                    let Some(path) = picked.await.and_then(|paths| paths.into_iter().next()) else {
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
    .into_any_element()
}

fn downloads(app: &mut SeekApp, _window: &mut Window, cx: &mut Context<SeekApp>) -> AnyElement {
    let theme = app.theme.clone();
    let settings = app.settings();
    // This machine's default folders mean nothing for a seekd elsewhere.
    let local_paths = if app.remote { None } else { Paths::platform() };
    let shown = effective_download_folders(&settings, local_paths.as_ref());
    let mut folders = group("Folders", &theme);
    if app.remote {
        folders = folders.child(note(REMOTE_FOLDERS.to_owned(), &theme));
    }
    let folders = folders
        .child(note("Finished downloads", &theme))
        .child(choose_folder(
            "download-folder",
            &shown.folder,
            &theme,
            app.remote,
            cx,
            |settings, path| settings.downloads.folder = path,
        ))
        .child(note("Downloads in progress", &theme))
        .child(choose_folder(
            "incomplete-folder",
            &shown.incomplete_folder,
            &theme,
            app.remote,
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
        .flex_col()
        .h(px(96.0))
        .rounded(theme.radius)
        .overflow_hidden()
        .border_1()
        .border_color(hsla(p.border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .h(px(16.0))
                .px(px(6.0))
                .bg(hsla(p.chrome))
                .child(line(14.0, p.accent))
                .child(line(18.0, p.text))
                .child(line(14.0, p.text_muted))
                .child(div().flex_1())
                .child(
                    div()
                        .w(px(34.0))
                        .h(px(8.0))
                        .rounded(px(2.0))
                        .bg(hsla(p.surface)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(6.0))
                .p(px(8.0))
                .bg(hsla(p.background))
                .child(
                    div()
                        .flex()
                        .gap(px(5.0))
                        .items_center()
                        .child(line(60.0, p.text))
                        .child(
                            div()
                                .w(px(18.0))
                                .h(px(7.0))
                                .rounded(px(2.0))
                                .border_1()
                                .border_color(hsla(p.accent)),
                        ),
                )
                .child(div().h(px(8.0)).rounded(px(2.0)).bg(hsla(p.selection)))
                .child(line(50.0, p.text_muted)),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(1.0))
                .h(px(14.0))
                .px(px(6.0))
                .pb(px(3.0))
                .bg(hsla(p.chrome))
                .children(
                    [3.0, 5.0, 4.0, 7.0, 6.0, 8.0, 5.0]
                        .map(|h| div().w(px(2.0)).h(px(h)).bg(hsla(p.accent))),
                )
                .child(div().w(px(6.0)))
                .children(
                    [2.0, 3.0, 2.0, 4.0, 3.0].map(|h| div().w(px(2.0)).h(px(h)).bg(hsla(p.upload))),
                ),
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
        .child(div().w(px(180.0)).child(text_field(&app.inputs.accent_hex, &theme)));

    let appearance = &settings.appearance;
    let contrast_group = group("Contrast", &theme).child(segmented(
        "contrast",
        &[
            (Contrast::Soft, "Soft"),
            (Contrast::Standard, "Standard"),
            (Contrast::High, "High"),
        ],
        &appearance.contrast,
        &theme,
        cx,
        |settings, value| settings.appearance.contrast = value,
    ));
    let corners_group = group("Corners", &theme).child(segmented(
        "corners",
        &[
            (Corners::Square, "Square"),
            (Corners::Soft, "Soft"),
            (Corners::Round, "Round"),
        ],
        &appearance.corners,
        &theme,
        cx,
        |settings, value| settings.appearance.corners = value,
    ));
    let density_group = group("Density", &theme).child(segmented(
        "density",
        &[
            (Density::Compact, "Compact"),
            (Density::Cozy, "Cozy"),
            (Density::Roomy, "Roomy"),
        ],
        &appearance.density,
        &theme,
        cx,
        |settings, value| settings.appearance.density = value,
    ));
    let custom_font = match &appearance.font {
        Font::Custom(name) => Font::Custom(name.clone()),
        _ => Font::Custom(String::new()),
    };
    let font_group = group("Font", &theme)
        .child(segmented(
            "font",
            &[
                (Font::Bundled, "IBM Plex Sans"),
                (Font::System, "System"),
                (custom_font, "Other"),
            ],
            &appearance.font,
            &theme,
            cx,
            |settings, value| settings.appearance.font = value,
        ))
        .when(matches!(appearance.font, Font::Custom(_)), |group| {
            group
                .child(note(
                    "Type the name of a font installed on this computer and press Enter.",
                    &theme,
                ))
                .child(
                    div()
                        .w(px(240.0))
                        .child(text_field(&app.inputs.custom_font, &theme)),
                )
        });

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
                .bg(c.chrome)
                .flex()
                .gap(theme.unit * 2.0)
                .child(div().text_color(c.text_muted).child("21:04"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.accent)
                        .child("seek"),
                )
                .child("This is how messages and lists look at this size."),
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
        .child(contrast_group)
        .child(corners_group)
        .child(font_group)
        .child(density_group)
        .child(text_group)
        .child(motion_group)
        .into_any_element()
}

/// A row of mutually exclusive choices. The chosen one is filled with the
/// accent and drawn bold, so it reads without colour too.
fn segmented<T: Clone + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    current: &T,
    theme: &SeekTheme,
    cx: &mut Context<SeekApp>,
    edit: impl Fn(&mut Settings, T) + Clone + 'static,
) -> impl IntoElement {
    let c = theme.colors;
    let same_kind = |a: &T, b: &T| a == b || std::mem::discriminant(a) == std::mem::discriminant(b);
    let segments = options.iter().enumerate().map(|(index, (value, label))| {
        let selected = same_kind(value, current);
        let value = value.clone();
        let edit = edit.clone();
        div()
            .id((id, index))
            .flex_1()
            .flex()
            .justify_center()
            .py(theme.unit * 1.5)
            .rounded(theme.radius)
            .cursor_pointer()
            .when(selected, |segment| {
                segment
                    .bg(c.accent)
                    .text_color(c.accent_text)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!selected, |segment| {
                segment
                    .text_color(c.text_muted)
                    .hover(move |style| style.bg(c.surface_hover).text_color(c.text))
            })
            .on_click(cx.listener(move |app, _, window, cx| {
                let value = value.clone();
                let edit = edit.clone();
                app.update_settings(|settings| edit(settings, value), window, cx);
            }))
            .child(*label)
    });
    div()
        .flex()
        .gap(px(4.0))
        .p(px(4.0))
        .rounded(theme.radius * 1.3)
        .bg(c.chrome)
        .children(segments)
}
