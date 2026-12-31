//! The app's UI state: connections, tabs, query results, menus and toasts.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::ui::results::ROW_HEIGHT;
use datadam_core::domain::ServerError;
use datadam_core::domain::failure::{Explained, explain};

#[derive(Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Default)]
pub enum ConnStatus {
    #[default]
    Disconnected,
    Connecting,
    Connected(ServerInfo),
    Failed(String),
}

#[derive(Default)]
pub struct ConnState {
    pub status: ConnStatus,
    pub databases: Load<Vec<String>>,
    pub tables: HashMap<String, Load<Vec<TableInfo>>>,
    /// Which of the tables of each loaded database the filter of the navigator
    /// keeps, by their place in the list. Empty without a filter.
    pub(super) kept: HashMap<String, Vec<usize>>,
    /// When `status` last changed (drives the "ping" on the status dot).
    pub since: Option<Instant>,
    /// When loading the databases failed, and the tables of each: such an
    /// error shakes.
    pub databases_failed: Option<Instant>,
    pub tables_failed: HashMap<String, Instant>,
    /// Foreign keys per database, loaded when a result needs them.
    pub fks: FkCache,
    /// The names of tables and columns, for the suggestions in SQL editors.
    pub schemas: SchemaCache,
    /// Primary and foreign keys per table (database, name), for the drawings
    /// of related rows.
    pub relations: HashMap<(String, String), TableRelations>,
    /// Goes up when these three are cleared, and never starts again.
    /// An answer to what was asked in an earlier round is not kept.
    pub round: u64,
    /// Requests waiting for the connection to be established.
    pub(super) pending: Vec<Request>,
}

impl ConnState {
    pub fn database_names(&self) -> &[String] {
        match &self.databases {
            Load::Ready(v) => v,
            _ => &[],
        }
    }

    pub fn is_connected(&self) -> bool {
        matches!(self.status, ConnStatus::Connected(_))
    }

    /// Connecting, or loading databases or tables.
    pub fn is_busy(&self) -> bool {
        matches!(self.status, ConnStatus::Connecting)
            || matches!(self.databases, Load::Loading)
            || self.tables.values().any(|t| matches!(t, Load::Loading))
    }

    /// Forgets the keys and names of tables, also those that are still on their way.
    pub(super) fn forget_keys(&mut self) {
        self.fks.clear();
        self.relations.clear();
        self.schemas.clear();
        self.round += 1;
    }

    pub(super) fn set_status(&mut self, status: ConnStatus, at: Instant) {
        self.status = status;
        self.since = Some(at);
    }
}

/// Scroll position of a result grid, so only the visible rows get drawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct GridScroll {
    pub x: f32,
    pub y: f32,
    pub height: f32,
    pub width: f32,
}

/// What the navigator last said about its place in the tree. The view can be
/// further by now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NavView {
    pub top: f32,
    /// Zero until it is known.
    pub size: iced::Size,
}

/// Why a run gave nothing.
pub struct Failure {
    pub sql: String,
    pub said: ServerError,
    pub explained: Explained,
}

impl Failure {
    pub(super) fn new(dialect: Dialect, sql: String, said: ServerError) -> Self {
        Self {
            explained: explain(dialect, &sql, &said),
            sql,
            said,
        }
    }

    /// All that the server said, for the log and to copy.
    pub fn full_text(&self) -> String {
        match &self.said.code {
            Some(code) => format!("Error {code}: {}", self.said),
            None => format!("Error: {}", self.said),
        }
    }

    /// The short version, for a notification.
    pub(super) fn summary(&self) -> String {
        let Explained {
            title, text, tip, ..
        } = &self.explained;
        match tip {
            Some(tip) => format!("{title}. {tip}"),
            None => format!("{title}. {text}"),
        }
    }
}

/// What a run is for. All but the first two keep the rows on the screen.
#[derive(Debug, Default, Clone)]
pub enum Doing {
    #[default]
    Run,
    /// The rows of a table that shows none yet.
    Load,
    /// Its first rows are there already.
    Rest,
    /// The same query again, for more rows.
    More,
    /// The rows of a table again. `same` when nothing about them was changed,
    /// such as the order or the filter.
    Reload { same: bool },
    /// The same query again, for a file or the clipboard. Counts its rows.
    Export(Exporting),
}

/// How far an export of all rows is, as the screen says it. The rows come in
/// bursts, much faster than anyone can read. So this looks at them once in a
/// while, and counts evenly to what it saw until it looks again.
#[derive(Debug, Default, Clone)]
pub struct Exporting {
    written: Arc<AtomicU64>,
    /// How many times it looked.
    looks: u32,
    /// What it saw the last two times.
    from: u64,
    to: u64,
    /// The number of rows to show.
    pub rows: u64,
}

impl Exporting {
    /// How long it waits before it looks again.
    const LOOK: Duration = Duration::from_millis(500);

    pub(super) fn new(written: Arc<AtomicU64>) -> Self {
        Self {
            written,
            ..Self::default()
        }
    }

    /// The time to show. It changes when this looks at the rows.
    pub fn seconds(&self) -> f32 {
        (Self::LOOK * self.looks).as_secs_f32()
    }

    /// Without `glide` the rows go at once to what it saw.
    fn tick(&mut self, elapsed: Duration, glide: bool) {
        let looks = elapsed.as_secs_f64() / Self::LOOK.as_secs_f64();
        if looks as u32 != self.looks {
            self.looks = looks as u32;
            self.from = self.to;
            self.to = self.written.load(Ordering::Relaxed);
        }
        let part = if glide { looks.fract() } else { 1.0 };
        let more = self.to.saturating_sub(self.from) as f64 * part;
        self.rows = self.from + more as u64;
    }
}

/// How long the rows of a table load before the tab shows that. Most are there
/// sooner, and then that would only flicker.
const QUIET_LOAD: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct QueryState {
    pub running: bool,
    pub started: Option<Instant>,
    /// Where the run puts its first rows.
    pub(super) first: Option<Arc<FirstRows>>,
    /// What the run that is going on does for the results.
    pub doing: Doing,
    /// What the results are from, to ask for more of them.
    pub(super) ran: Option<Ran>,
    /// Shared with the exports that are still running.
    pub results: Vec<Arc<ResultSet>>,
    pub selected: usize,
    pub error: Option<Failure>,
    pub scroll: GridScroll,
    /// When the last run finished (flash, count-up, fade-in, shake).
    pub finished: Option<Instant>,
    /// Client-side sort of the selected result (SQL tabs).
    pub sort: Option<Sort>,
    /// Rows of the selected result in the order the server sent them, kept
    /// while it is sorted so the sort can be undone.
    pub(super) natural: Option<Vec<Vec<Cell>>>,
    /// Selected block of cells in the shown result.
    pub selection: Option<GridSelection>,
    /// [`App::settings_number`] when the last run was asked for, and that of
    /// the run the results are from.
    pub(super) asked_with: u64,
    pub(super) loaded_with: u64,
    /// Changes whenever the shown rows change (new run, result, sort), so
    /// anything holding row/column positions can tell it is out of date.
    pub generation: u64,
}

/// A block of selected cells: from where it started to where it ends now,
/// as (row, column) of the shown (possibly sorted) result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSelection {
    pub anchor: (usize, usize),
    pub focus: (usize, usize),
    /// The mouse button is still down: entering a cell moves the focus.
    pub dragging: bool,
}

impl GridSelection {
    pub fn block(&self) -> Block {
        Block::spanning(self.anchor, self.focus)
    }
}

/// Sort on one result column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub column: usize,
    pub descending: bool,
}

/// Next step when a column header is clicked: ascending → descending → off.
pub(super) fn next_sort(current: Option<Sort>, column: usize) -> Option<Sort> {
    match current {
        Some(s) if s.column == column && !s.descending => Some(Sort {
            column,
            descending: true,
        }),
        Some(s) if s.column == column => None,
        _ => Some(Sort {
            column,
            descending: false,
        }),
    }
}

impl QueryState {
    pub(super) fn start(&mut self) {
        self.running = true;
        self.started = Some(Instant::now());
        self.error = None;
        self.first = None;
        self.doing = Doing::Run;
        self.changed();
    }

    /// What the last run failed with, as the server said it.
    pub fn error_text(&self) -> Option<&str> {
        self.error.as_ref().map(|e| e.said.message.as_str())
    }

    /// Whether there are rows to see, also while a run goes on.
    pub fn shows_rows(&self) -> bool {
        !self.running || !matches!(self.doing, Doing::Run | Doing::Load)
    }

    /// Whether the tab shows that a run goes on.
    pub fn shows_busy(&self, now: Instant) -> bool {
        let quiet = matches!(self.doing, Doing::Load | Doing::Reload { .. })
            && self
                .started
                .is_some_and(|s| now.saturating_duration_since(s) < QUIET_LOAD);
        self.running && !quiet
    }

    /// The query of the results when there are rows that are not loaded, and it
    /// can be asked for them.
    pub fn unread(&self) -> Option<&Ran> {
        let ran = self.ran.as_ref().filter(|_| self.error.is_none())?;
        ran.has_unread(&self.results).then_some(ran)
    }

    /// What to ask when the end of the loaded rows comes near.
    pub(super) fn wants_more(&self) -> Option<Ran> {
        // Sorted here, new rows would come in between.
        if self.running || self.sort.is_some() || self.scroll.y <= 0.0 {
            return None;
        }
        let more = self.unread()?.more()?;
        let seen = (self.scroll.y + self.scroll.height) / ROW_HEIGHT;
        (seen * 2.0 > self.results[0].rows.len() as f32).then_some(more)
    }

    /// Whether scrolling will get more.
    pub fn grows(&self) -> bool {
        self.sort.is_none() && self.unread().is_some_and(|r| r.more().is_some())
    }

    /// Starts a run that keeps the results.
    pub(super) fn start_beside(&mut self, doing: Doing) {
        self.running = true;
        self.started = Some(Instant::now());
        self.first = None;
        self.doing = doing;
    }

    /// Brings what the screen says about an export up to date.
    pub(super) fn tick_export(&mut self, motion: Motion) {
        if let (Doing::Export(export), Some(started)) = (&mut self.doing, self.started) {
            export.tick(
                motion.now.saturating_duration_since(started),
                motion.enabled,
            );
        }
    }

    /// Shows the first rows of the run, when there are new ones.
    pub(super) fn show_first(&mut self, now: Instant) -> bool {
        let set = self.first.as_ref().filter(|_| self.running);
        let Some(set) = set.and_then(|first| first.take()) else {
            return false;
        };
        if matches!(self.doing, Doing::Rest) {
            // More of the same rows.
            let selection = self.selection;
            self.set_results(vec![set]);
            self.selection = selection;
        } else {
            self.clear_sort();
            self.selected = 0;
            self.scroll = GridScroll::default();
            self.finished = Some(now);
            self.set_results(vec![set]);
        }
        self.doing = Doing::Rest;
        true
    }

    /// The shown rows changed: positions held elsewhere are no longer valid.
    pub(super) fn changed(&mut self) {
        self.selection = None;
        self.generation += 1;
    }

    /// Shows result set `i` of a script, in server order.
    pub(super) fn show_result(&mut self, i: usize) {
        self.clear_sort();
        self.selected = i;
        self.changed();
    }

    /// Replaces the results with those of a finished run.
    pub(super) fn set_results(&mut self, sets: Vec<ResultSet>) {
        self.results = sets.into_iter().map(Arc::new).collect();
        self.loaded_with = self.asked_with;
        self.changed();
    }

    /// Whether there are rows to see from before the settings that have this
    /// number.
    pub(super) fn shows_other_than(&self, settings: u64) -> bool {
        let shown = self.shows_rows() && self.error.is_none() && !self.results.is_empty();
        shown && self.loaded_with != settings
    }

    /// Index of the result that is shown.
    pub(super) fn selected_index(&self) -> usize {
        self.selected.min(self.results.len().saturating_sub(1))
    }

    /// Sorts the shown result on the client, or restores the server order.
    pub(super) fn sort_by(&mut self, sort: Option<Sort>) {
        let i = self.selected_index();
        let Some(rs) = self.results.get_mut(i) else {
            return;
        };
        let natural = self.natural.get_or_insert_with(|| rs.rows.clone());
        let mut rows = natural.clone();
        if let Some(s) = sort {
            rows.sort_by(|a, b| {
                let ord = match (a.get(s.column), b.get(s.column)) {
                    (Some(x), Some(y)) => x.sort_cmp(y),
                    _ => std::cmp::Ordering::Equal,
                };
                if s.descending { ord.reverse() } else { ord }
            });
        } else {
            self.natural = None;
        }
        // A new one: an export may still be reading the old rows.
        *rs = Arc::new(ResultSet {
            rows,
            columns: rs.columns.clone(),
            truncated: rs.truncated,
            affected_rows: rs.affected_rows,
            last_insert_id: rs.last_insert_id,
            elapsed: rs.elapsed,
        });
        self.sort = sort;
        self.changed();
    }

    /// Forgets the client-side sort, putting the shown result back in server order.
    pub(super) fn clear_sort(&mut self) {
        if self.sort.is_some() {
            self.sort_by(None);
        }
        self.sort = None;
        self.natural = None;
    }

    pub fn selected_result(&self) -> Option<&Arc<ResultSet>> {
        self.results
            .get(self.selected.min(self.results.len().saturating_sub(1)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqlPane {
    Editor,
    Results,
}

pub struct SqlTab {
    pub editor: text_editor::Content,
    /// What was edited in `editor`, to undo it.
    pub(super) history: edit_history::EditHistory,
    pub database: Option<String>,
    /// Split between the editor (top) and the results (bottom).
    pub split: pane_grid::State<SqlPane>,
    pub query: QueryState,
    pub commit_mode: CommitMode,
    /// The transaction on the tab's session.
    pub tx: Transaction,
    /// The run in flight was preceded by `START TRANSACTION`.
    pub began: bool,
    /// A commit (`true`) or rollback (`false`) waiting for the server.
    pub ending: Option<bool>,
    /// Where the session is when no database is chosen.
    pub session_database: SessionDatabase,
    /// Tables were changed since their names were last loaded.
    pub(super) tables_changed: bool,
}

/// What the rows of a table are asked for with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Asked {
    pub filter: String,
    pub order_by: String,
    pub limit: usize,
}

impl Asked {
    /// Whether it is about the same rows: the server gets the text of a field
    /// without the spaces around it.
    fn is_same(&self, other: &Asked) -> bool {
        self.differs(other) == Unapplied::default()
    }

    fn differs(&self, other: &Asked) -> Unapplied {
        Unapplied {
            filter: self.filter.trim() != other.filter.trim(),
            order_by: self.order_by.trim() != other.order_by.trim(),
            limit: self.limit != other.limit,
        }
    }
}

/// The fields of a data tab with something else in them than was asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unapplied {
    pub filter: bool,
    pub order_by: bool,
    pub limit: bool,
}

/// What there is to say about the rows of a data tab that do not belong to
/// what the fields above them say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromBefore {
    /// The rows for the other filter, order or limit are on their way.
    Loading,
    /// Something was typed, and nobody asked for its rows.
    NotApplied,
}

impl FromBefore {
    /// At the rows.
    pub fn note(self) -> &'static str {
        match self {
            FromBefore::Loading => "Rows from before, loading…",
            FromBefore::NotApplied => "Rows from before, press Enter",
        }
    }

    /// About a copy or an export of them.
    pub(super) fn sentence(self) -> &'static str {
        match self {
            FromBefore::Loading => "These rows are from before, the new ones are still loading.",
            FromBefore::NotApplied => "From before what you typed, which is not applied yet.",
        }
    }
}

/// What the loads of a data tab are for. The fields can have another text by
/// the time their rows come.
#[derive(Default)]
pub(super) struct Loads {
    /// The last one that was sent.
    pub asked: Asked,
    /// The one that the rows are from.
    pub shown: Asked,
    /// One that was asked for while another was running: it comes after that.
    pub again: Option<Asked>,
    /// The last one began while the tab said already that its rows are from
    /// before, so that is no news.
    pub said_before: bool,
}

pub struct DataTab {
    pub database: String,
    pub table: String,
    pub filter: ClauseText,
    pub(super) loads: Box<Loads>,
    pub order_by: ClauseText,
    /// Column (by name) and direction picked by clicking a header; `None` when
    /// ORDER BY was typed by hand or is empty.
    pub sort: Option<(String, bool)>,
    pub limit: String,
    pub query: QueryState,
    /// Columns and keys, to know whether and how rows can be edited.
    pub structure: Load<TableStructure>,
}

impl DataTab {
    pub fn clause(&self, clause: Clause) -> &ClauseText {
        match clause {
            Clause::Where => &self.filter,
            Clause::OrderBy => &self.order_by,
        }
    }

    /// Changes the text of a field. Another order than that of the header that
    /// was clicked takes its arrow away.
    pub(super) fn change<T>(
        &mut self,
        clause: Clause,
        change: impl FnOnce(&mut ClauseText) -> T,
    ) -> T {
        match clause {
            Clause::Where => change(&mut self.filter),
            Clause::OrderBy => {
                let before = self.order_by.text();
                let result = change(&mut self.order_by);
                if self.order_by.text() != before {
                    self.sort = None;
                }
                result
            }
        }
    }

    /// Whether what the tab shows, or waits for, is from before the settings
    /// that have this number: it can be from another server.
    pub(super) fn is_outdated(&self, settings: u64) -> bool {
        let shown = !self.query.results.is_empty();
        self.query.asked_with != settings || (shown && self.query.loaded_with != settings)
    }

    /// Indexes (in the shown result) of the primary key columns, or why rows
    /// of this table can't be edited.
    pub fn key_columns(&self) -> Result<Vec<usize>, String> {
        let structure = match &self.structure {
            Load::Ready(s) => s,
            Load::Failed(e) => {
                return Err(format!("Read-only: loading the structure failed ({e})"));
            }
            Load::Idle | Load::Loading => return Err("Loading structure…".into()),
        };
        let rs = self
            .query
            .selected_result()
            .ok_or_else(|| "Load the data first".to_string())?;
        rows::key_columns(structure, rs)
    }

    pub fn editable(&self) -> bool {
        self.key_columns().is_ok()
    }

    /// Whether it is not known yet if rows can be changed.
    pub fn awaits_key(&self) -> bool {
        matches!(self.structure, Load::Idle | Load::Loading)
            || (self.query.running && self.query.selected_result().is_none())
    }

    /// What a load now does: rows that are shown stay until the new ones come.
    pub(super) fn next_load(&self) -> Doing {
        if self.query.error.is_some() || self.query.selected_result().is_none() {
            return Doing::Load;
        }
        Doing::Reload {
            same: self.loads.asked.is_same(&self.loads.shown),
        }
    }

    /// What is in the fields.
    pub(super) fn typed(&self) -> Asked {
        Asked {
            filter: self.filter.text(),
            order_by: self.order_by.text(),
            limit: parse_limit(&self.limit, DEFAULT_DATA_LIMIT),
        }
    }

    /// What the rows will be from when all that was asked for is there.
    pub(super) fn wanted(&self) -> &Asked {
        let again = self.loads.again.as_ref().filter(|_| self.query.running);
        again.unwrap_or(&self.loads.asked)
    }

    fn has_rows_in_view(&self) -> bool {
        let q = &self.query;
        q.shows_rows() && q.error.is_none() && q.selected_result().is_some()
    }

    /// Which fields were not run yet. None without rows: then there is nothing
    /// to take for the answer.
    pub fn unapplied(&self) -> Unapplied {
        if !self.has_rows_in_view() {
            return Unapplied::default();
        }
        self.typed().differs(self.wanted())
    }

    /// Whether the rows in view are not those of the fields.
    pub fn from_before(&self) -> Option<FromBefore> {
        if self.query.running
            && self.has_rows_in_view()
            && !self.wanted().is_same(&self.loads.shown)
        {
            return Some(FromBefore::Loading);
        }
        (self.unapplied() != Unapplied::default()).then_some(FromBefore::NotApplied)
    }

    /// How much of that note is to be seen. When it is news it comes slowly:
    /// most rows are there before it is, and then it would only flicker.
    pub fn note_shown(&self, motion: Motion) -> f32 {
        if self.loads.said_before || !self.query.running {
            return 1.0;
        }
        motion.linear(self.query.started, 400)
    }

    /// The primary key of a shown row.
    pub fn row_key(&self, row: usize) -> Option<RowKey> {
        let keys = self.key_columns().ok()?;
        rows::row_key(self.query.selected_result()?, &keys, row)
    }

    /// The table's columns, once its structure is loaded.
    pub(super) fn columns(&self) -> Option<&[ColumnInfo]> {
        match &self.structure {
            Load::Ready(s) => Some(&s.columns),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureView {
    Columns,
    Indexes,
    Ddl,
    Info,
}

/// The exact row count of a Structure tab's table.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CountState {
    #[default]
    Idle,
    Counting,
    /// `at` is the local time of the count, `HH:MM`.
    Done {
        rows: u64,
        at: String,
    },
    Failed(String),
}

pub struct StructureTab {
    pub database: String,
    pub table: String,
    pub structure: Load<TableStructure>,
    pub props: Load<TableProps>,
    pub count: CountState,
    pub view: StructureView,
    /// Read-only editor that shows the DDL (selectable, with highlighting).
    pub ddl: text_editor::Content,
    /// When the structure arrived (fade-in).
    pub loaded: Option<Instant>,
}

impl StructureTab {
    /// Something is still on its way: the structure, the properties or the
    /// exact count (so the tab shows a spinner and animations keep running).
    pub fn is_loading(&self) -> bool {
        matches!(self.structure, Load::Idle | Load::Loading)
            || matches!(self.props, Load::Loading)
            || self.count == CountState::Counting
    }
}

// There are only a few tabs, so their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum TabKind {
    Sql(SqlTab),
    Data(DataTab),
    Structure(StructureTab),
    Relations(Box<RelationsTab>),
}

impl TabKind {
    pub(super) fn query_mut(&mut self) -> Option<&mut QueryState> {
        match self {
            TabKind::Sql(s) => Some(&mut s.query),
            TabKind::Data(d) => Some(&mut d.query),
            TabKind::Structure(_) | TabKind::Relations(_) => None,
        }
    }

    pub fn query(&self) -> Option<&QueryState> {
        match self {
            TabKind::Sql(s) => Some(&s.query),
            TabKind::Data(d) => Some(&d.query),
            TabKind::Structure(_) | TabKind::Relations(_) => None,
        }
    }

    /// Waiting for the worker: a query, the structure or related rows.
    pub fn is_busy(&self) -> bool {
        match self {
            TabKind::Structure(s) => s.is_loading(),
            TabKind::Relations(r) => r.is_loading(),
            _ => self.query().is_some_and(|q| q.running),
        }
    }

    /// Whether the tab shows that it waits.
    pub fn shows_busy(&self, now: Instant) -> bool {
        self.is_busy() && self.query().is_none_or(|q| q.shows_busy(now))
    }
}

pub struct Tab {
    pub id: TabId,
    pub conn: ConnId,
    pub title: String,
    pub kind: TabKind,
    pub opened: Instant,
    /// Finished work the user has not looked at yet (tab is in the background).
    pub unseen: bool,
}

/// A node in the navigator tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Node {
    Conn(ConnId),
    Db(ConnId, String),
    Table(ConnId, String, String),
}

/// A popup menu: from the menu bar, or a context menu (right-click).
#[derive(Debug, Clone, PartialEq)]
pub enum Menu {
    File,
    Sql,
    View,
    Help,
    NewConnection,
    Conn(ConnId),
    Db(ConnId, String),
    Table(ConnId, String, String),
    Cell {
        tab: TabId,
        row: usize,
        col: usize,
    },
    /// A value in the drawing of related rows, as it is copied.
    Value(String),
}

pub struct PasswordPrompt {
    pub conn: ConnId,
    pub name: String,
    /// Why the password is asked.
    pub reason: String,
    /// Whether there is certainly no saved password that can be used. Only then
    /// an empty answer may be saved: it replaces what is there.
    pub nothing_saved: bool,
    pub input: String,
    pub opened: Instant,
}

pub struct OpenMenu {
    pub menu: Menu,
    pub at: Point,
    pub opened: Instant,
    /// Opened with the keyboard, which then goes on in it.
    pub focus: bool,
    pub submenu: Option<OpenSubmenu>,
    /// In a menu that leads to a submenu: which other entry the mouse is on.
    pub over: Option<usize>,
    /// Where the mouse was when a key put this menu under it. It opens no
    /// submenu until it moves.
    pub resting: Option<Point>,
}

/// The menu next to the entry of [`OpenMenu`] that leads to it.
pub struct OpenSubmenu {
    pub menu: Menu,
    /// Opened with the keyboard, which then goes on in it.
    pub focus: bool,
    pub opened: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

/// A short notification in the bottom-right corner.
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub born: Instant,
    pub ttl: Duration,
    /// Set when the toast starts sliding out.
    pub closing: Option<Instant>,
}

/// Buttons that briefly show "Copied".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTarget {
    Result(TabId),
    Ddl(TabId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainPane {
    Navigator,
    Center,
    Log,
}

/// An entry in the "Database" pick list of a SQL editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbChoice(pub Option<String>);

impl fmt::Display for DbChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or("(none)"))
    }
}

/// The pane the keyboard works in: Tab and Shift+Tab move between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivePane {
    Navigator,
    /// The SQL editor of the active (SQL) tab.
    Editor,
    /// The result grid of the active tab.
    Grid,
    /// The drawing of related rows of the active tab.
    Drawing,
}

/// Something that would drop open transactions, waiting for "Roll back".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingDiscard {
    CloseTab(TabId),
    Disconnect(ConnId),
    /// Deleting the connection, which closes its tabs.
    Delete(ConnId),
    /// Saving the connection dialog, when the changes need a new session.
    Save(ConnId),
    Quit,
    /// Restarting into a new version.
    Restart,
}

/// SQL waiting for "Run anyway": it changes data on a cautious connection, or
/// has an `UPDATE` or `DELETE` without a `WHERE`.
pub struct PendingRun {
    pub tab: TabId,
    pub conn: ConnId,
    pub database: Option<String>,
    pub sql: String,
    /// The statements that write, for the confirmation.
    pub writes: Vec<String>,
    /// The `UPDATE` and `DELETE` statements without a `WHERE`.
    pub unbounded: Vec<String>,
    pub asked: Instant,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn selection_block_any_direction() {
        let sel = GridSelection {
            anchor: (5, 3),
            focus: (1, 1),
            dragging: false,
        };
        assert_eq!(
            sel.block(),
            Block {
                rows: 1..6,
                cols: 1..4
            }
        );
    }

    #[test]
    pub(super) fn sorting_clears_selection() {
        let mut q = QueryState {
            results: vec![Arc::new(ResultSet {
                columns: vec![datadam_core::domain::ColumnMeta {
                    name: "a".into(),
                    type_name: "INT".into(),
                    origin: None,
                }],
                rows: vec![vec![Cell::Text("2".into())], vec![Cell::Text("1".into())]],
                truncated: false,
                affected_rows: 0,
                last_insert_id: None,
                elapsed: Default::default(),
            })],
            selection: Some(GridSelection {
                anchor: (0, 0),
                focus: (1, 0),
                dragging: false,
            }),
            ..QueryState::default()
        };
        q.sort_by(Some(Sort {
            column: 0,
            descending: false,
        }));
        assert_eq!(q.selection, None);
        q.selection = Some(GridSelection {
            anchor: (0, 0),
            focus: (0, 0),
            dragging: false,
        });
        q.start();
        assert_eq!(q.selection, None, "a new run clears it too");
    }

    #[test]
    pub(super) fn every_result_change_bumps_the_generation() {
        let mut q = QueryState {
            results: vec![Arc::new(ResultSet {
                columns: vec![datadam_core::domain::ColumnMeta {
                    name: "a".into(),
                    type_name: "INT".into(),
                    origin: None,
                }],
                rows: vec![vec![Cell::Text("1".into())]],
                truncated: false,
                affected_rows: 0,
                last_insert_id: None,
                elapsed: Default::default(),
            })],
            ..QueryState::default()
        };
        let mut seen = vec![q.generation];
        q.sort_by(Some(Sort {
            column: 0,
            descending: true,
        }));
        seen.push(q.generation);
        q.clear_sort();
        seen.push(q.generation);
        q.start();
        seen.push(q.generation);
        q.show_result(0);
        seen.push(q.generation);
        q.set_results(Vec::new());
        seen.push(q.generation);
        let mut unique = seen.clone();
        unique.dedup();
        assert_eq!(unique, seen, "each change gets a new generation: {seen:?}");
    }

    #[test]
    pub(super) fn header_click_cycles_ascending_descending_off() {
        let asc = Some(Sort {
            column: 1,
            descending: false,
        });
        let desc = Some(Sort {
            column: 1,
            descending: true,
        });
        assert_eq!(next_sort(None, 1), asc);
        assert_eq!(next_sort(asc, 1), desc);
        assert_eq!(next_sort(desc, 1), None);
        // Another column starts over at ascending.
        assert_eq!(
            next_sort(desc, 2),
            Some(Sort {
                column: 2,
                descending: false
            })
        );
    }
}
