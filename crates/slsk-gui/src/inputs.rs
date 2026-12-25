//! The text inputs. GPUI keeps an input's text in its own entity, so they
//! are created once with the root view and read when the user acts.

use gpui::{AppContext, Context, Entity, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use slsk_config::settings::Settings;
use slsk_core::api::Command;
use slsk_core::emoji::replace_codes;

use crate::app::SeekApp;
use crate::model::search::{MEGABYTE, SearchFilters, filters_from_text};
use crate::model::settings_form::{Field, apply_field, field_text};

pub struct Inputs {
    pub login_username: Entity<InputState>,
    pub login_password: Entity<InputState>,
    pub search_query: Entity<InputState>,
    pub filter_min_bitrate: Entity<InputState>,
    pub filter_min_size: Entity<InputState>,
    pub filter_max_size: Entity<InputState>,
    pub filter_extensions: Entity<InputState>,
    pub chat_composer: Entity<InputState>,
    pub room_composer: Entity<InputState>,
    pub emoji_search: Entity<InputState>,
    pub new_chat: Entity<InputState>,
    pub browse_user: Entity<InputState>,
    pub add_user: Entity<InputState>,
    pub room_filter: Entity<InputState>,
    pub accent_hex: Entity<InputState>,
    pub custom_font: Entity<InputState>,
    pub font_scale: Entity<SliderState>,
    pub settings_fields: Vec<(Field, Entity<InputState>)>,
}

fn input(placeholder: &str, window: &mut Window, cx: &mut Context<SeekApp>) -> Entity<InputState> {
    let placeholder = placeholder.to_owned();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

fn on_enter(
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SeekApp>,
    action: impl Fn(&mut SeekApp, &mut Window, &mut Context<SeekApp>) + 'static,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |app, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                action(app, window, cx);
            }
        },
    )
}

fn on_change(
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<SeekApp>,
    action: impl Fn(&mut SeekApp, &mut Window, &mut Context<SeekApp>) + 'static,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |app, _, event: &InputEvent, window, cx| {
            if let InputEvent::Change = event {
                action(app, window, cx);
            }
        },
    )
}

impl Inputs {
    pub fn new(window: &mut Window, cx: &mut Context<SeekApp>) -> (Self, Vec<Subscription>) {
        let login_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Password")
                .masked(true)
        });
        let inputs = Self {
            login_username: input("Username", window, cx),
            login_password,
            search_query: input("Search the network", window, cx),
            filter_min_bitrate: input("Min kbps", window, cx),
            filter_min_size: input("Min MB", window, cx),
            filter_max_size: input("Max MB", window, cx),
            filter_extensions: input("flac mp3", window, cx),
            chat_composer: input("Message", window, cx),
            room_composer: input("Message the room", window, cx),
            emoji_search: input("Search emoji", window, cx),
            new_chat: input("Message a user", window, cx),
            browse_user: input("Browse a user", window, cx),
            add_user: input("Username", window, cx),
            room_filter: input("Find a room", window, cx),
            accent_hex: input("#f2b33d", window, cx),
            custom_font: input("Font name, like Inter", window, cx),
            font_scale: cx.new(|_| {
                SliderState::new()
                    .min(0.75)
                    .max(1.5)
                    .step(0.05)
                    .default_value(1.0)
            }),
            settings_fields: Field::ALL
                .iter()
                .map(|field| (*field, input("", window, cx)))
                .collect(),
        };

        let mut subscriptions = vec![
            on_enter(&inputs.login_username, window, cx, SeekApp::connect),
            on_enter(&inputs.login_password, window, cx, SeekApp::connect),
            on_enter(&inputs.search_query, window, cx, SeekApp::start_search),
            on_enter(
                &inputs.chat_composer,
                window,
                cx,
                SeekApp::send_private_message,
            ),
            on_enter(
                &inputs.room_composer,
                window,
                cx,
                SeekApp::send_room_message,
            ),
            on_enter(&inputs.new_chat, window, cx, |app, window, cx| {
                let user = app.inputs.take(&app.inputs.new_chat.clone(), window, cx);
                if !user.is_empty() {
                    app.open_chat(&user, cx);
                }
            }),
            on_enter(&inputs.browse_user, window, cx, |app, window, cx| {
                let user = app.inputs.take(&app.inputs.browse_user.clone(), window, cx);
                if !user.is_empty() {
                    app.browse_user(&user, cx);
                }
            }),
            on_enter(&inputs.add_user, window, cx, |app, window, cx| {
                let user = app.inputs.take(&app.inputs.add_user.clone(), window, cx);
                if !user.is_empty() {
                    app.client.send(Command::AddBuddy(user));
                }
            }),
            on_change(&inputs.room_filter, window, cx, |_, _, cx| cx.notify()),
            on_enter(&inputs.accent_hex, window, cx, SeekApp::apply_accent_hex),
            on_enter(&inputs.custom_font, window, cx, SeekApp::apply_custom_font),
        ];
        subscriptions.extend(crate::emoji::subscribe(&inputs, window, cx));
        subscriptions.push(cx.subscribe_in(
            &inputs.font_scale,
            window,
            |app, _, event: &SliderEvent, window, cx| match event {
                SliderEvent::Change(SliderValue::Single(scale)) => {
                    let scale = *scale;
                    app.preview_settings(
                        |settings| settings.appearance.font_scale = scale,
                        window,
                        cx,
                    );
                }
                SliderEvent::Release(SliderValue::Single(scale)) => {
                    let scale = *scale;
                    app.update_settings(
                        |settings| settings.appearance.font_scale = scale,
                        window,
                        cx,
                    );
                }
                _ => {}
            },
        ));
        for filter in [
            &inputs.filter_min_bitrate,
            &inputs.filter_min_size,
            &inputs.filter_max_size,
            &inputs.filter_extensions,
        ] {
            subscriptions.push(on_change(filter, window, cx, SeekApp::apply_filter_inputs));
        }
        for (field, entity) in &inputs.settings_fields {
            let field = *field;
            subscriptions.push(cx.subscribe_in(
                entity,
                window,
                move |app, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        app.commit_settings_field(field, window, cx);
                    }
                },
            ));
        }
        (inputs, subscriptions)
    }

    pub fn text(&self, input: &Entity<InputState>, cx: &gpui::App) -> String {
        input.read(cx).value().to_string()
    }

    pub fn set(input: &Entity<InputState>, text: &str, window: &mut Window, cx: &mut gpui::App) {
        let text = text.to_owned();
        input.update(cx, |state, cx| state.set_value(text, window, cx));
    }

    /// Reads the trimmed text and clears the input, for "type and press Enter".
    pub fn take(
        &self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> String {
        let text = self.text(input, cx).trim().to_owned();
        Self::set(input, "", window, cx);
        text
    }

    /// # Panics
    /// Never: `Inputs::new` makes an input for every field.
    pub fn settings_field(&self, field: Field) -> &Entity<InputState> {
        &self
            .settings_fields
            .iter()
            .find(|(candidate, _)| *candidate == field)
            .expect("every settings field has an input")
            .1
    }

    /// Only empty inputs are filled, so a settings echo from the engine
    /// never overwrites what the user is typing.
    pub fn fill_from_settings(&self, settings: &Settings, window: &mut Window, cx: &mut gpui::App) {
        if self.text(&self.login_username, cx).is_empty() {
            Self::set(&self.login_username, &settings.account.username, window, cx);
        }
        let scale = settings.appearance.font_scale;
        self.font_scale.update(cx, |slider, cx| {
            if slider.value() != SliderValue::Single(scale) {
                slider.set_value(scale, window, cx);
            }
        });
        for (field, entity) in &self.settings_fields {
            if self.text(entity, cx).is_empty() {
                Self::set(entity, &field_text(settings, *field), window, cx);
            }
        }
    }

    pub fn filters(&self, cx: &gpui::App) -> SearchFilters {
        filters_from_text(
            &self.text(&self.filter_min_bitrate, cx),
            &self.text(&self.filter_min_size, cx),
            &self.text(&self.filter_max_size, cx),
            &self.text(&self.filter_extensions, cx),
        )
    }

    pub fn show_filters(&self, filters: &SearchFilters, window: &mut Window, cx: &mut gpui::App) {
        let number = |value: Option<u64>| value.map_or_default(|v| v.to_string());
        Self::set(
            &self.filter_min_bitrate,
            &number(filters.min_bitrate.map(u64::from)),
            window,
            cx,
        );
        Self::set(
            &self.filter_min_size,
            &number(filters.min_size.map(|b| b / MEGABYTE)),
            window,
            cx,
        );
        Self::set(
            &self.filter_max_size,
            &number(filters.max_size.map(|b| b / MEGABYTE)),
            window,
            cx,
        );
        Self::set(
            &self.filter_extensions,
            &filters.extensions.join(" "),
            window,
            cx,
        );
    }
}

impl SeekApp {
    pub fn send_private_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(username) = self.ui.active_chat.clone() else {
            return;
        };
        let text = self
            .inputs
            .take(&self.inputs.chat_composer.clone(), window, cx);
        if !text.is_empty() {
            self.client.send(Command::SendPrivateMessage {
                username,
                text: replace_codes(&text),
            });
        }
    }

    pub fn send_room_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(room) = self.ui.active_room.clone() else {
            return;
        };
        let text = self
            .inputs
            .take(&self.inputs.room_composer.clone(), window, cx);
        if !text.is_empty() {
            self.client.send(Command::SayInRoom {
                room,
                text: replace_codes(&text),
            });
        }
    }

    pub fn apply_filter_inputs(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.ui.active_search else {
            return;
        };
        let view = self.ui.search_views.entry(id).or_default();
        let filters = SearchFilters {
            free_slot_only: view.filters.free_slot_only,
            ..self.inputs.filters(cx)
        };
        if view.filters != filters {
            view.filters = filters;
            self.refresh_search_rows(id);
            cx.notify();
        }
    }

    pub fn select_search(
        &mut self,
        id: slsk_core::api::SearchId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui.active_search = Some(id);
        let filters = self.ui.search_views.entry(id).or_default().filters.clone();
        self.inputs.show_filters(&filters, window, cx);
        cx.notify();
    }

    pub fn commit_settings_field(
        &mut self,
        field: Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.inputs.text(self.inputs.settings_field(field), cx);
        let mut settings = self.settings();
        match apply_field(&mut settings, field, &text) {
            Ok(()) => {
                self.ui.form_errors.remove(&field);
                if settings != self.settings() {
                    self.update_settings(|current| *current = settings, window, cx);
                }
            }
            Err(message) => {
                self.ui.form_errors.insert(field, message);
            }
        }
        cx.notify();
    }

    pub fn apply_custom_font(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .inputs
            .text(&self.inputs.custom_font, cx)
            .trim()
            .to_owned();
        if !name.is_empty() {
            self.update_settings(
                |settings| settings.appearance.font = slsk_config::settings::Font::Custom(name),
                window,
                cx,
            );
        }
    }

    pub fn apply_accent_hex(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.inputs.text(&self.inputs.accent_hex, cx);
        if let Ok(color) = slsk_config::theme::Color::parse(text.trim()) {
            self.update_settings(
                |settings| settings.appearance.accent = Some(color),
                window,
                cx,
            );
        }
    }
}
