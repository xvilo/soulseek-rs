//! Browsing one user's shared files: a folder tree and the files in the
//! selected folder.

pub mod tree;

use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent};
use slsk_core::api::{Command, RemoteFile};
use slsk_core::state::BrowseState;
use slsk_proto::types::{FileEntry, SharedFolder};

use crate::app::{Action, Context};
use crate::screens::list::move_selection;
use crate::widgets::text_field::TextField;
use tree::{TreeNode, folder_tree, parent, visible};

pub const KEYS: &[(&str, &str)] = &[
    ("/", "Browse another user"),
    ("→ ←", "Open / close a folder"),
    ("Tab", "Switch between folders and files"),
    ("Enter / d", "Download the file or folder"),
    ("D", "Download the folder of the selected file"),
    ("m", "Message the user"),
    ("[ ]", "Previous / next user"),
    ("x", "Close the user's tab"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseFocus {
    User,
    Tree,
    Files,
}

/// What we remember about one user's shares while browsing them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowseView {
    pub tree: Vec<TreeNode>,
    pub expanded: HashSet<String>,
    pub tree_selected: usize,
    pub tree_offset: usize,
    pub file_selected: usize,
    pub file_offset: usize,
}

impl BrowseView {
    fn build(folders: &[SharedFolder]) -> Self {
        let tree = folder_tree(folders);
        let expanded = tree
            .iter()
            .filter(|node| node.depth == 0)
            .map(|node| node.path.clone())
            .collect();
        Self {
            tree,
            expanded,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn visible(&self) -> Vec<&TreeNode> {
        visible(&self.tree, &self.expanded)
    }

    #[must_use]
    pub fn selected_folder(&self) -> Option<&TreeNode> {
        self.visible().get(self.tree_selected).copied()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseScreen {
    pub user_input: TextField,
    pub focus: BrowseFocus,
    pub active: Option<String>,
    views: HashMap<String, BrowseView>,
}

impl Default for BrowseScreen {
    fn default() -> Self {
        Self {
            user_input: TextField::default(),
            focus: BrowseFocus::Tree,
            active: None,
            views: HashMap::new(),
        }
    }
}

/// The files the peer listed in exactly this folder.
#[must_use]
pub fn files_in<'a>(folders: &'a [SharedFolder], path: &str) -> &'a [FileEntry] {
    folders
        .iter()
        .find(|folder| folder.path == path)
        .map_or(&[], |folder| folder.files.as_slice())
}

impl BrowseScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        self.focus == BrowseFocus::User
    }

    pub fn open(&mut self, username: &str) {
        self.active = Some(username.to_owned());
        self.views.remove(username);
        self.focus = BrowseFocus::Tree;
    }

    /// The active user's name, falling back to the first browsed user.
    #[must_use]
    pub fn current<'a>(&self, names: &[&'a str]) -> Option<&'a str> {
        self.active
            .as_deref()
            .and_then(|active| names.iter().find(|name| **name == active))
            .or_else(|| names.first())
            .copied()
    }

    /// The view for a loaded browse, built on first use.
    pub fn view(&mut self, username: &str, state: &BrowseState) -> Option<&mut BrowseView> {
        let BrowseState::Loaded(folders) = state else {
            self.views.remove(username);
            return None;
        };
        Some(
            self.views
                .entry(username.to_owned())
                .or_insert_with(|| BrowseView::build(folders)),
        )
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        if self.focus == BrowseFocus::User {
            match key.code {
                KeyCode::Enter => {
                    let username = self.user_input.value().trim().to_owned();
                    self.user_input.clear();
                    if username.is_empty() {
                        self.focus = BrowseFocus::Tree;
                    } else {
                        cx.act(Action::Browse(username));
                    }
                }
                KeyCode::Esc | KeyCode::Tab => self.focus = BrowseFocus::Tree,
                _ => {
                    self.user_input.handle_key(key);
                }
            }
            return;
        }

        let names: Vec<String> = cx.state.browses.keys().cloned().collect();
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let current = self.current(&name_refs).map(str::to_owned);
        let position = current
            .as_ref()
            .and_then(|current| names.iter().position(|name| name == current));
        match key.code {
            KeyCode::Char('/' | 'i') => {
                self.focus = BrowseFocus::User;
                return;
            }
            KeyCode::Char('[') => {
                if let Some(position) = position {
                    self.active = names.get(position.saturating_sub(1)).cloned();
                }
                return;
            }
            KeyCode::Char(']') => {
                if let Some(position) = position {
                    self.active = names.get(position + 1).or(names.last()).cloned();
                }
                return;
            }
            _ => {}
        }
        let Some(username) = current else {
            if key.code == KeyCode::Enter {
                self.focus = BrowseFocus::User;
            }
            return;
        };
        match key.code {
            KeyCode::Char('x') => {
                cx.state.browses.remove(&username);
                self.views.remove(&username);
                self.active = None;
                return;
            }
            KeyCode::Char('m') => {
                cx.act(Action::OpenPrivateChat(username));
                return;
            }
            _ => {}
        }
        let Some(BrowseState::Loaded(folders)) = cx.state.browses.get(&username) else {
            return;
        };
        let folders = folders.clone();
        let mut focus = self.focus;
        let Some(view) = self.view(&username, &BrowseState::Loaded(folders.clone())) else {
            return;
        };
        let command = match focus {
            BrowseFocus::Tree => tree_key(view, key, &username, &mut focus),
            BrowseFocus::Files => files_key(view, key, &username, &folders),
            BrowseFocus::User => None,
        };
        self.focus = match (key.code, focus) {
            (KeyCode::Tab, BrowseFocus::Tree) => BrowseFocus::Files,
            (KeyCode::Tab | KeyCode::Esc | KeyCode::Left, BrowseFocus::Files) => BrowseFocus::Tree,
            _ => focus,
        };
        if let Some(command) = command {
            cx.send(command);
        }
    }
}

fn tree_key(
    view: &mut BrowseView,
    key: KeyEvent,
    username: &str,
    focus: &mut BrowseFocus,
) -> Option<Command> {
    let visible_count = view.visible().len();
    if move_selection(&mut view.tree_selected, visible_count, key.code) {
        view.file_selected = 0;
        return None;
    }
    let node = view.selected_folder()?.clone();
    match key.code {
        KeyCode::Right | KeyCode::Char('l') if node.has_children => {
            view.expanded.insert(node.path);
        }
        KeyCode::Enter | KeyCode::Char(' ') if node.has_children => {
            if !view.expanded.remove(&node.path) {
                view.expanded.insert(node.path);
            }
        }
        KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => *focus = BrowseFocus::Files,
        KeyCode::Left | KeyCode::Char('h') => {
            if !view.expanded.remove(&node.path)
                && let Some(parent) = parent(&node.path)
                && let Some(index) = view.visible().iter().position(|n| n.path == parent)
            {
                view.tree_selected = index;
            }
        }
        KeyCode::Char('d' | 'D') => {
            return Some(Command::DownloadFolder {
                username: username.to_owned(),
                folder: node.path,
            });
        }
        _ => {}
    }
    None
}

fn files_key(
    view: &mut BrowseView,
    key: KeyEvent,
    username: &str,
    folders: &[SharedFolder],
) -> Option<Command> {
    let folder = view.selected_folder()?.path.clone();
    let files = files_in(folders, &folder);
    if move_selection(&mut view.file_selected, files.len(), key.code) {
        return None;
    }
    match key.code {
        KeyCode::Enter | KeyCode::Char('d') => {
            let file = files.get(view.file_selected)?;
            Some(Command::Download {
                username: username.to_owned(),
                file: RemoteFile {
                    path: format!("{folder}\\{}", file.name),
                    size: file.size,
                    attributes: file.attributes.clone(),
                },
            })
        }
        KeyCode::Char('D') => Some(Command::DownloadFolder {
            username: username.to_owned(),
            folder,
        }),
        _ => None,
    }
}
