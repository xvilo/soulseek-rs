//! The Connect view: attaching to a `seekd` by address and access token,
//! by its pairing code somewhere on screen, by a `seek://` link, or by
//! picking a saved one. Whatever comes from outside the app is only
//! offered: attaching to a stranger's `seekd` would hand it the account
//! password at the next login.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext, Context, Entity, EventEmitter, Subscription, Task, WeakEntity, Window};
use gpui_component::input::{InputEvent, InputState};
use slsk_config::servers::{SavedServer, ServerFiles, Servers};
use slsk_core::remote::{PairingLink, save_server};

use crate::screen::{Access, ScreenReader, pairing_links, platform_reader};
use crate::theme::SeekTheme;

const LOOK_INTERVAL: Duration = Duration::from_secs(1);

type TryServer = dyn Fn(&PairingLink) -> Result<(), String> + Send + Sync;

/// What the view reaches outside the app, so tests can stand in for it.
#[derive(Clone)]
pub struct ConnectServices {
    /// Blocks until the server answered or the attempt failed.
    pub try_server: Arc<TryServer>,
    pub screen: Arc<dyn ScreenReader>,
    /// Starts Seek again with these arguments, next to this copy.
    pub restart: Arc<dyn Fn(Vec<String>) -> std::io::Result<()>>,
}

impl ConnectServices {
    /// Call it at start: once an update has replaced the program, Linux no
    /// longer says where it is.
    pub fn real() -> Self {
        let exe = std::env::current_exe().map_err(|err| err.to_string());
        Self {
            try_server: Arc::new(|link| {
                slsk_core::remote::try_server(link).map_err(|err| err.to_string())
            }),
            screen: platform_reader(),
            restart: Arc::new(move |args| {
                let exe = exe.clone().map_err(std::io::Error::other)?;
                std::process::Command::new(exe)
                    .args(args)
                    .spawn()
                    .map(|_| ())
            }),
        }
    }
}

pub enum ConnectEvent {
    Closed,
    Chosen(SavedServer),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Screen,
    /// A link the OS opened Seek with; refusing it closes the view.
    Os,
    Pasted,
}

/// Where looking for a code on screen stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    Starting,
    Looking,
    AsksEachTime {
        found_nothing: bool,
    },
    NeedsPermission {
        asked: bool,
    },
    Unavailable,
    Failed {
        error: String,
        /// The one look a click asked for failed, so only another click
        /// looks again.
        asked: bool,
    },
}

pub struct ConnectPanel {
    pub address: Entity<InputState>,
    pub token: Entity<InputState>,
    pub theme: SeekTheme,
    pub saved: Vec<SavedServer>,
    pub current: Option<String>,
    pub scan: Scan,
    /// The code on screen belongs to the server already in use.
    pub sees_current: bool,
    pub error: Option<String>,
    files: ServerFiles,
    services: ConnectServices,
    offer: Option<(PairingLink, Source)>,
    refused: Vec<PairingLink>,
    attempt: Option<Task<()>>,
    single_look: Option<Task<()>>,
    _looking: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConnectEvent> for ConnectPanel {}

impl ConnectPanel {
    pub fn new(
        files: ServerFiles,
        current: Option<String>,
        services: ConnectServices,
        link: Option<PairingLink>,
        theme: SeekTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://seek.example.com"));
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Access token")
                .masked(true)
        });
        let subscriptions = [&address, &token]
            .map(|input| {
                cx.subscribe_in(input, window, |panel, _, event, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        panel.submit(window, cx);
                    }
                })
            })
            .into();
        Self {
            address,
            token,
            theme,
            saved: Servers::load(&files.paths).servers,
            current,
            scan: Scan::Starting,
            sees_current: false,
            error: None,
            files,
            services,
            offer: link.map(|link| (link, Source::Os)),
            refused: Vec::new(),
            attempt: None,
            single_look: None,
            _looking: cx.spawn(async move |panel, cx| Self::keep_looking(&panel, cx).await),
            _subscriptions: subscriptions,
        }
    }

    pub fn fields(&self) -> (Entity<InputState>, Entity<InputState>) {
        (self.address.clone(), self.token.clone())
    }

    /// The server waiting for the user to accept it.
    pub fn offered(&self) -> Option<&PairingLink> {
        self.offer.as_ref().map(|(link, _)| link)
    }

    pub fn is_connecting(&self) -> bool {
        self.attempt.is_some()
    }

    pub fn is_reading_once(&self) -> bool {
        self.single_look.is_some()
    }

    pub fn offer_link(&mut self, link: PairingLink, cx: &mut Context<Self>) {
        self.attempt = None;
        self.error = None;
        self.offer = Some((link, Source::Os));
        cx.notify();
    }

    /// Connects to what was typed. Reads the fields, so Enter in either and
    /// the button do the same.
    pub fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.attempt.is_some() {
            return;
        }
        let address = self.address.read(cx).value().to_string();
        let token = self.token.read(cx).value().to_string();
        match PairingLink::from_typed(&address, &token) {
            Ok(link) if address.trim_start().starts_with("seek://") => {
                self.error = None;
                self.offer = Some((link, Source::Pasted));
            }
            Ok(link) => self.connect(link, cx),
            Err(error) => self.error = Some(sentence(&error.to_string())),
        }
        cx.notify();
    }

    pub fn accept(&mut self, cx: &mut Context<Self>) {
        if let Some((link, _)) = &self.offer
            && self.attempt.is_none()
        {
            self.connect(link.clone(), cx);
        }
    }

    pub fn refuse(&mut self, cx: &mut Context<Self>) {
        self.attempt = None;
        self.error = None;
        match self.offer.take() {
            Some((_, Source::Os)) => self.close(cx),
            Some((link, Source::Screen)) => self.refused.push(link),
            Some((_, Source::Pasted)) | None => {}
        }
        cx.notify();
    }

    /// Dropping an attempt under way means its outcome is never acted on.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.attempt = None;
        cx.emit(ConnectEvent::Closed);
    }

    pub fn pick_saved(&mut self, server: &SavedServer, cx: &mut Context<Self>) {
        self.attempt = None;
        cx.emit(ConnectEvent::Chosen(server.clone()));
    }

    fn connect(&mut self, link: PairingLink, cx: &mut Context<Self>) {
        if self.current.as_ref() == Some(&link.url) {
            self.error = Some("Seek is already connected to this server.".into());
            cx.notify();
            return;
        }
        self.error = None;
        let try_server = self.services.try_server.clone();
        let tried = link.clone();
        let answer = cx.background_spawn(async move { try_server(&tried) });
        self.attempt = Some(cx.spawn(async move |panel, cx| {
            let answer = answer.await;
            let _ = panel.update(cx, |panel, cx| panel.tried(&link, answer, cx));
        }));
        cx.notify();
    }

    fn tried(&mut self, link: &PairingLink, answer: Result<(), String>, cx: &mut Context<Self>) {
        self.attempt = None;
        let saved = answer.and_then(|()| {
            let (saved, list) = save_server(&self.files, link);
            self.saved = list;
            saved
        });
        match saved {
            Ok(server) => cx.emit(ConnectEvent::Chosen(server)),
            Err(error) => self.error = Some(sentence(&error)),
        }
        cx.notify();
    }

    /// Runs until the view closes. Each look finishes before the next one
    /// starts.
    async fn keep_looking(panel: &WeakEntity<Self>, cx: &mut gpui::AsyncApp) {
        loop {
            let screen = panel.update(cx, |panel, _| {
                (panel.offer.is_none() && panel.attempt.is_none())
                    .then(|| panel.services.screen.clone())
            });
            match screen {
                Err(_) => return,
                Ok(None) => {}
                Ok(Some(screen)) => {
                    let (access, links) = cx
                        .background_spawn(async move {
                            let access = screen.access();
                            let links = (access == Access::Ready).then(|| look(screen.as_ref()));
                            (access, links)
                        })
                        .await;
                    let seen = panel.update(cx, |panel, cx| panel.looked(access, links, cx));
                    if seen.is_err() {
                        return;
                    }
                }
            }
            cx.background_executor().timer(LOOK_INTERVAL).await;
        }
    }

    fn looked(
        &mut self,
        access: Access,
        links: Option<Result<Vec<PairingLink>, String>>,
        cx: &mut Context<Self>,
    ) {
        let scan = match (access, links) {
            (_, Some(Ok(links))) => {
                self.saw(links);
                Scan::Looking
            }
            (_, Some(Err(error))) => Scan::Failed {
                error,
                asked: false,
            },
            (Access::Ready, None) => Scan::Looking,
            (Access::AsksEachTime, None) => Scan::AsksEachTime {
                found_nothing: matches!(
                    self.scan,
                    Scan::AsksEachTime {
                        found_nothing: true
                    }
                ),
            },
            (Access::NeedsPermission, None) => Scan::NeedsPermission {
                asked: matches!(self.scan, Scan::NeedsPermission { asked: true }),
            },
            (Access::Unavailable, None) => Scan::Unavailable,
        };
        if !matches!(self.scan, Scan::Failed { asked: true, .. }) {
            self.scan = scan;
        }
        cx.notify();
    }

    fn saw(&mut self, links: Vec<PairingLink>) {
        self.sees_current = links
            .iter()
            .any(|link| self.current.as_ref() == Some(&link.url));
        // The user may have opened a link or started connecting meanwhile.
        if self.offer.is_some() || self.attempt.is_some() {
            return;
        }
        self.offer = links
            .into_iter()
            .find(|link| self.current.as_ref() != Some(&link.url) && !self.refused.contains(link))
            .map(|link| (link, Source::Screen));
        if self.offer.is_some() {
            self.error = None;
        }
    }

    /// The button for systems that don't let Seek look by itself.
    pub fn find_code(&mut self, cx: &mut Context<Self>) {
        let screen = self.services.screen.clone();
        if let Scan::NeedsPermission { asked } = &mut self.scan {
            *asked = true;
            cx.background_spawn(async move { screen.ask_permission() })
                .detach();
        } else if self.single_look.is_none() {
            self.refused.clear();
            let links = cx.background_spawn(async move { look(screen.as_ref()) });
            self.single_look = Some(cx.spawn(async move |panel, cx| {
                let links = links.await;
                let _ = panel.update(cx, |panel, cx| panel.looked_once(links, cx));
            }));
        }
        cx.notify();
    }

    fn looked_once(&mut self, links: Result<Vec<PairingLink>, String>, cx: &mut Context<Self>) {
        self.single_look = None;
        self.scan = match links {
            Ok(links) => {
                let found_nothing = links.is_empty();
                self.saw(links);
                Scan::AsksEachTime { found_nothing }
            }
            Err(error) => Scan::Failed { error, asked: true },
        };
        cx.notify();
    }
}

fn look(screen: &dyn ScreenReader) -> Result<Vec<PairingLink>, String> {
    screen.capture().map(|screens| pairing_links(&screens))
}

/// Errors are phrased to follow a colon; on their own they read better as
/// a sentence.
fn sentence(error: &str) -> String {
    let mut letters = error.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    let rest = letters.as_str().trim_end_matches('.');
    first.map_or_else(String::new, |first| format!("{first}{rest}."))
}
