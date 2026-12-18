//! The search screen: a query box, a tab per search and a results table.

pub mod results;

use crossterm::event::{KeyCode, KeyEvent};
use slsk_core::api::{Command, SearchId};
use slsk_core::state::{AppState, SearchTab};

use crate::app::{Action, Context};
use crate::screens::list::move_selection;
use crate::widgets::text_field::TextField;
use results::{Filters, Row, Sort, build_rows, row_key};

pub const KEYS: &[(&str, &str)] = &[
    ("/", "Type a new search"),
    ("Enter", "Download the file or folder"),
    ("D", "Download the whole folder"),
    ("b", "Browse the user's files"),
    ("m", "Message the user"),
    ("f", "Edit filters (Space toggles free slot)"),
    ("s / S", "Change sort / reverse it"),
    ("[ ]", "Previous / next search tab"),
    ("x", "Close the search tab"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchFocus {
    Query,
    Filters,
    Results,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterField {
    MinBitrate,
    MinSize,
    MaxSize,
    Extensions,
    FreeSlot,
}

impl FilterField {
    pub const ALL: [Self; 5] = [
        Self::MinBitrate,
        Self::MinSize,
        Self::MaxSize,
        Self::Extensions,
        Self::FreeSlot,
    ];

    fn next(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    fn previous(self) -> Self {
        let index = Self::ALL
            .iter()
            .position(|field| *field == self)
            .unwrap_or(0);
        Self::ALL[(index + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// What the user typed into the filter bar. Kept as text so a half-typed
/// number isn't lost; `Filters` holds the parsed values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilterInputs {
    pub min_bitrate: TextField,
    pub min_size: TextField,
    pub max_size: TextField,
    pub extensions: TextField,
}

/// Per-tab view state: filters, sort, selection and the cached rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabView {
    pub id: SearchId,
    pub inputs: FilterInputs,
    pub filters: Filters,
    pub sort: Sort,
    pub selected: usize,
    pub offset: usize,
    rows: Vec<Row>,
    /// The result count and settings the rows were built from; the rows
    /// are rebuilt only when one of these changes.
    built_from: Option<(usize, Filters, Sort)>,
}

impl TabView {
    fn new(id: SearchId) -> Self {
        Self {
            id,
            inputs: FilterInputs::default(),
            filters: Filters::default(),
            sort: Sort::default(),
            selected: 0,
            offset: 0,
            rows: Vec::new(),
            built_from: None,
        }
    }

    pub fn refresh(&mut self, tab: &SearchTab) {
        let key = (tab.results.len(), self.filters.clone(), self.sort);
        if self.built_from.as_ref() != Some(&key) {
            let selected_key = self
                .rows
                .get(self.selected)
                .map(|row| row_key(row, &tab.results));
            let rows = build_rows(&tab.results, &self.filters, self.sort);
            self.selected = selected_key
                .and_then(|wanted| {
                    rows.iter()
                        .position(|row| row_key(row, &tab.results) == wanted)
                })
                .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
            self.rows = rows;
            self.built_from = Some(key);
        }
    }

    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    fn parse_filters(&mut self) {
        self.filters.min_bitrate = self.inputs.min_bitrate.value().trim().parse().ok();
        self.filters.min_size_mb = self.inputs.min_size.value().trim().parse().ok();
        self.filters.max_size_mb = self.inputs.max_size.value().trim().parse().ok();
        self.filters.extensions = self
            .inputs
            .extensions
            .value()
            .split([',', ' '])
            .map(|extension| extension.trim().trim_start_matches('.').to_lowercase())
            .filter(|extension| !extension.is_empty())
            .collect();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchScreen {
    pub query: TextField,
    pub focus: SearchFocus,
    pub filter_field: FilterField,
    /// Index into `AppState::searches`.
    pub active: usize,
    views: Vec<TabView>,
}

impl Default for SearchScreen {
    fn default() -> Self {
        Self {
            query: TextField::default(),
            focus: SearchFocus::Results,
            filter_field: FilterField::MinBitrate,
            active: 0,
            views: Vec::new(),
        }
    }
}

impl SearchScreen {
    #[must_use]
    pub fn is_typing(&self) -> bool {
        match self.focus {
            SearchFocus::Query => true,
            SearchFocus::Filters => self.filter_field != FilterField::FreeSlot,
            SearchFocus::Results => false,
        }
    }

    /// The active tab and its view, with rows brought up to date.
    pub fn active_tab<'a>(&mut self, state: &'a AppState) -> Option<(&'a SearchTab, &mut TabView)> {
        let tab = state.searches.get(self.active)?;
        let view = self.view_mut(tab.id);
        view.refresh(tab);
        Some((tab, view))
    }

    fn view_mut(&mut self, id: SearchId) -> &mut TabView {
        let position = self
            .views
            .iter()
            .position(|view| view.id == id)
            .unwrap_or_else(|| {
                self.views.push(TabView::new(id));
                self.views.len() - 1
            });
        &mut self.views[position]
    }

    pub fn handle_key(&mut self, key: KeyEvent, cx: &mut Context) {
        match self.focus {
            SearchFocus::Query => self.handle_query_key(key, cx),
            SearchFocus::Filters => self.handle_filter_key(key, cx.state),
            SearchFocus::Results => self.handle_results_key(key, cx),
        }
    }

    fn handle_query_key(&mut self, key: KeyEvent, cx: &mut Context) {
        match key.code {
            KeyCode::Enter => {
                let query = self.query.value().trim().to_owned();
                if query.is_empty() {
                    return;
                }
                let id = cx.client.search(&query);
                cx.state.start_search(id, &query);
                self.active = cx.state.searches.len() - 1;
                self.query.clear();
                self.focus = SearchFocus::Results;
            }
            KeyCode::Esc | KeyCode::Tab => self.focus = SearchFocus::Results,
            KeyCode::Down if !cx.state.searches.is_empty() => self.focus = SearchFocus::Results,
            _ => {
                self.query.handle_key(key);
            }
        }
    }

    fn handle_filter_key(&mut self, key: KeyEvent, state: &AppState) {
        let field = self.filter_field;
        let Some((_, view)) = self.active_tab(state) else {
            return;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Enter | KeyCode::Down => self.focus = SearchFocus::Results,
            KeyCode::Tab => self.filter_field = field.next(),
            KeyCode::BackTab => self.filter_field = field.previous(),
            KeyCode::Char(' ') if field == FilterField::FreeSlot => {
                view.filters.free_slot_only = !view.filters.free_slot_only;
            }
            _ => {
                let input = match field {
                    FilterField::MinBitrate => &mut view.inputs.min_bitrate,
                    FilterField::MinSize => &mut view.inputs.min_size,
                    FilterField::MaxSize => &mut view.inputs.max_size,
                    FilterField::Extensions => &mut view.inputs.extensions,
                    FilterField::FreeSlot => return,
                };
                if input.handle_key(key) {
                    view.parse_filters();
                }
            }
        }
    }

    fn handle_results_key(&mut self, key: KeyEvent, cx: &mut Context) {
        match key.code {
            KeyCode::Char('/' | 'i') | KeyCode::Tab => {
                self.focus = SearchFocus::Query;
                return;
            }
            KeyCode::Enter if cx.state.searches.is_empty() => {
                self.focus = SearchFocus::Query;
                return;
            }
            KeyCode::Char('f') => {
                self.focus = SearchFocus::Filters;
                return;
            }
            KeyCode::Char('[') | KeyCode::Left => {
                self.active = self.active.saturating_sub(1);
                return;
            }
            KeyCode::Char(']') | KeyCode::Right => {
                self.active = (self.active + 1).min(cx.state.searches.len().saturating_sub(1));
                return;
            }
            KeyCode::Char('x') => {
                self.close_active(cx);
                return;
            }
            _ => {}
        }
        let Some((tab, view)) = self.active_tab(cx.state) else {
            return;
        };
        if move_selection(&mut view.selected, view.rows.len(), key.code) {
            return;
        }
        let Some(row) = view.rows.get(view.selected).cloned() else {
            return;
        };
        let result_index = match row {
            Row::Folder { first, .. } => first,
            Row::File(index) => index,
        };
        let result = &tab.results[result_index];
        let download_folder = Command::DownloadFolder {
            username: result.username.clone(),
            folder: result.file.folder().to_owned(),
        };
        match key.code {
            KeyCode::Char('s') => view.sort.key = view.sort.key.next(),
            KeyCode::Char('S') => view.sort.reversed = !view.sort.reversed,
            KeyCode::Enter | KeyCode::Char('d') => match row {
                Row::File(_) => cx.client.send(Command::Download {
                    username: result.username.clone(),
                    file: result.file.clone(),
                }),
                Row::Folder { .. } => cx.client.send(download_folder),
            },
            KeyCode::Char('D') => cx.client.send(download_folder),
            KeyCode::Char('b') => cx.actions.push(Action::Browse(result.username.clone())),
            KeyCode::Char('m') => cx
                .actions
                .push(Action::OpenPrivateChat(result.username.clone())),
            _ => {}
        }
    }

    fn close_active(&mut self, cx: &mut Context) {
        let Some(tab) = cx.state.searches.get(self.active) else {
            return;
        };
        let id = tab.id;
        cx.state.close_search(id);
        cx.send(Command::CancelSearch(id));
        self.views.retain(|view| view.id != id);
        self.active = self.active.min(cx.state.searches.len().saturating_sub(1));
    }
}
