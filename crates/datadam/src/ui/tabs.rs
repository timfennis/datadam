//! Contents of the editor tabs: SQL editor, data viewer and structure.

use iced::keyboard::{Key, Modifiers, key};
use iced::widget::text_editor::{Binding, KeyPress};
use iced::widget::{
    button, center, column, container, pane_grid, pick_list, responsive, row, rule, scrollable,
    space, table, text, text_editor, text_input, tooltip,
};
use iced::{Alignment, Element, Fill};

use crate::app::{
    Action, ActivePane, App, Clause, CompletionMessage, ConnState, ConnStatus, CopyTarget,
    CountState, DataTab, DbChoice, Doing, FromBefore, Load, Message, OpenCompletion, QueryState,
    Sort, SqlPane, SqlTab, StructureTab, StructureView, Tab, TabKind, loaded_before,
    outdated_reason,
};
use crate::ui::anim::{self, Motion};
use crate::ui::below::with_words_below;
use crate::ui::caret_popup::{Popup, caret_popup};
use crate::ui::clause_input::{clause_id, clause_input};
use crate::ui::driver_icon::driver_icon_on_primary;
use crate::ui::highlight::{self, SqlHighlighter};
use crate::ui::navigator::tip;
use crate::ui::pane_click::pane_click;
use crate::ui::place::one_line;
use crate::ui::query_error;
use crate::ui::results::{ROW_HEIGHT, result_grid};
use crate::ui::text_width::{shorten_middle, text_width};
use crate::ui::{completion, format, row_graph, style};
use crate::worker::TabId;
use datadam_core::domain::{ColumnInfo, IndexInfo, TableKind};
use datadam_core::domain::{ConnId, ConnectionMode, Dialect, DriverKind};
use datadam_core::usecase::transaction::CommitMode;

pub fn welcome<'a>(no_connections: bool) -> Element<'a, Message> {
    let mut content = column![
        text("Datadam").size(style::size::DISPLAY).font(style::BOLD),
        text("Database tool for MySQL, MariaDB and PostgreSQL").style(style::weak_text),
        space().height(20),
    ]
    .spacing(4)
    .align_x(Alignment::Center);

    if no_connections {
        content = content.push(
            row(DriverKind::ALL.into_iter().map(|kind| {
                let label = text(format!("New {} connection", kind.label()));
                let label = row![driver_icon_on_primary(kind), label].spacing(8);
                button(label.align_y(Alignment::Center))
                    .on_press(Message::Do(Action::NewConnection(kind)))
                    .into()
            }))
            .spacing(10)
            // In a small window they do not fit next to each other.
            .wrap()
            .align_x(Alignment::Center),
        );
    } else {
        content = content.extend([
            text("Expand a connection on the left to connect.").into(),
            text("Double-click a table to view its data,").into(),
            text("or right-click for a SQL editor or its structure.").into(),
        ]);
    }
    center(content).into()
}

pub fn view<'a>(app: &'a App, tab: &'a Tab, conn: Option<&'a ConnState>) -> Element<'a, Message> {
    match &tab.kind {
        TabKind::Sql(t) => sql_tab(app, tab.id, app.dialect(tab.conn), t, conn),
        TabKind::Data(t) => data_tab(app, tab.id, t),
        TabKind::Relations(t) => column![
            above(outdated_line(app, tab.id, loaded_before)),
            row_graph::view(app, tab.id, tab.conn, t)
        ]
        .into(),
        TabKind::Structure(t) => structure_tab(app, tab.id, tab.conn, t),
    }
}

/// A button label with a spinner in front while `busy`.
fn busy_label<'a>(
    busy: bool,
    idle: &'a str,
    working: &'a str,
    motion: Motion,
) -> Element<'a, Message> {
    if busy {
        row![anim::spinner(14.0, motion), text(working)]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
    } else {
        text(idle).into()
    }
}

/// A copy button that says "Copied" for a moment after it was used.
fn copy_button<'a>(
    app: &App,
    target: CopyTarget,
    label: &'a str,
    on_press: Message,
) -> Element<'a, Message> {
    // Feedback, not decoration: shown even with animations off.
    let just = app.copied.is_some_and(|(t, at)| {
        t == target && app.motion.now.saturating_duration_since(at).as_millis() < 1500
    });
    let (label, style): (&str, fn(&iced::Theme, button::Status) -> button::Style) = if just {
        ("✔ Copied", button::success)
    } else {
        (label, style::secondary)
    };
    button(text(label).size(style::size::BODY))
        .style(style)
        .padding([3, 8])
        .on_press(on_press)
        .into()
}

// ---------------------------------------------------------------------------
// SQL editor
// ---------------------------------------------------------------------------

/// The commit mode switch, and while a transaction is open its size with
/// Commit and Rollback.
fn transaction_controls<'a>(id: TabId, t: &'a SqlTab, motion: Motion) -> Element<'a, Message> {
    let busy = t.query.running || t.ending.is_some();
    if t.tx.open {
        let (label, hint) = match t.tx.statements {
            0 => (
                "Transaction open".to_string(),
                "A transaction is open; nothing changed data yet.".to_string(),
            ),
            1 => (
                "Uncommitted: 1".to_string(),
                "A transaction is open; 1 statement changed data.".to_string(),
            ),
            n => (
                format!("Uncommitted: {n}"),
                format!("A transaction is open; {n} statements changed data."),
            ),
        };
        let count = tooltip(
            text(label).style(style::caution_text),
            tip(hint),
            tooltip::Position::Bottom,
        );
        let commit = busy_label(t.ending == Some(true), "Commit", "Committing…", motion);
        let rollback = busy_label(t.ending == Some(false), "Rollback", "Rolling back…", motion);
        return row![
            count,
            button(commit).on_press_maybe((!busy).then_some(Message::EndTransaction {
                tab: id,
                commit: true
            })),
            button(rollback)
                .style(style::secondary)
                .on_press_maybe((!busy).then_some(Message::EndTransaction {
                    tab: id,
                    commit: false
                })),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into();
    }
    let (label, hint) = match t.commit_mode {
        CommitMode::Manual => (
            "Manual commit",
            "Changes wait for Commit or Rollback. Click for auto-commit.",
        ),
        CommitMode::Auto => (
            "Auto-commit",
            "Every statement commits at once. Click for manual commit.",
        ),
    };
    tooltip(
        button(label)
            .style(style::secondary)
            .on_press_maybe((!busy).then_some(Message::ToggleCommitMode(id))),
        tip(hint),
        tooltip::Position::Bottom,
    )
    .into()
}

fn sql_tab<'a>(
    app: &'a App,
    id: TabId,
    dialect: Dialect,
    t: &'a SqlTab,
    conn: Option<&'a ConnState>,
) -> Element<'a, Message> {
    let running = t.query.running;
    // Loading more rows is not something the user asked for.
    let busy = running && !matches!(t.query.doing, Doing::More);
    let motion = app.motion;

    let databases: Vec<DbChoice> = std::iter::once(DbChoice(None))
        .chain(
            conn.map(|c| c.database_names())
                .unwrap_or_default()
                .iter()
                .map(|d| DbChoice(Some(d.clone()))),
        )
        .collect();

    let mut toolbar = row![
        tooltip(
            button(busy_label(busy, "▶ Run", "Running…", motion)).on_press_maybe(
                (!running).then_some(Message::Run {
                    tab: id,
                    script: false
                })
            ),
            tip("Selection or statement under the cursor (Ctrl+Enter)"),
            tooltip::Position::Bottom,
        ),
        tooltip(
            button("⏩ Script")
                .style(style::secondary)
                .on_press_maybe((!running).then_some(Message::Run {
                    tab: id,
                    script: true
                })),
            tip("Run all statements (Ctrl+Shift+Enter)"),
            tooltip::Position::Bottom,
        ),
        rule::vertical(1),
        text(match dialect {
            Dialect::MySql => "Database:",
            Dialect::Postgres => "Schema:",
        }),
        pick_list(databases, Some(DbChoice(t.database.clone())), move |c| {
            Message::SetDatabase(id, c)
        })
        .width(170),
    ]
    .spacing(8)
    .height(32)
    .align_y(Alignment::Center);

    let conn_mode = app.tab(id).map(|tab| app.mode(tab.conn));
    if conn_mode.is_some_and(ConnectionMode::allows_writes) {
        toolbar = toolbar
            .push(rule::vertical(1))
            .push(transaction_controls(id, t, motion));
    }

    match conn.map(|c| &c.status) {
        Some(ConnStatus::Failed(e)) => {
            toolbar = toolbar.push(tooltip(
                text("● not connected").style(style::error_text),
                tip(e.as_str()),
                tooltip::Position::Bottom,
            ));
        }
        Some(ConnStatus::Connecting) => {
            toolbar = toolbar.push(
                row![
                    anim::spinner(14.0, motion),
                    text("connecting…").style(style::weak_text)
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        _ => {}
    }

    let split = pane_grid(&t.split, move |_pane, kind, _maximized| {
        let body: Element<'a, Message> = match kind {
            SqlPane::Editor => editor(app, id, dialect, t),
            SqlPane::Results => {
                let database = t.database.as_deref();
                let results = query_results(app, id, &t.query, database, t.query.sort, false, None);
                column![above(outdated_line(app, id, loaded_before)), results]
                    .padding(iced::Padding::ZERO.top(6))
                    .into()
            }
        };
        let active = match kind {
            SqlPane::Editor => app.active_pane() == ActivePane::Editor,
            SqlPane::Results => app.active_pane() == ActivePane::Grid,
        };
        let pane = match kind {
            SqlPane::Editor => ActivePane::Editor,
            SqlPane::Results => ActivePane::Grid,
        };
        pane_grid::Content::new(pane_click(
            container(body)
                .padding(2)
                .style(style::active_outline(active)),
            Message::PaneClicked(pane),
        ))
    })
    .on_resize(8, move |e| Message::SplitResized(id, e))
    .spacing(4);

    let toolbar = pane_click(toolbar, Message::PaneClicked(ActivePane::Editor));
    column![toolbar, anim::progress_line(busy, motion), split]
        .spacing(4)
        .into()
}

/// The keys that are for the list with suggestions, and not for the editor.
pub(super) fn completion_key(
    list: Option<&OpenCompletion>,
    press: &KeyPress,
) -> Option<CompletionMessage> {
    let modifiers = press.modifiers;
    let Key::Named(key) = &press.key else {
        return (press.key == Key::Character(" ".into()) && modifiers == Modifiers::CTRL)
            .then_some(CompletionMessage::Ask);
    };
    match key {
        key::Named::Space if modifiers == Modifiers::CTRL => return Some(CompletionMessage::Ask),
        // On macOS the other one often switches the keyboard layout.
        key::Named::Escape if modifiers == Modifiers::ALT => return Some(CompletionMessage::Ask),
        _ => {}
    }
    list.filter(|c| c.has_items() && modifiers.is_empty())?;
    match key {
        key::Named::ArrowDown => Some(CompletionMessage::Move { down: true }),
        key::Named::ArrowUp => Some(CompletionMessage::Move { down: false }),
        key::Named::PageDown => Some(CompletionMessage::Page { down: true }),
        key::Named::PageUp => Some(CompletionMessage::Page { down: false }),
        key::Named::Tab => Some(CompletionMessage::Insert),
        key::Named::Enter => list?.takes_enter().then_some(CompletionMessage::Insert),
        _ => None,
    }
}

/// What a key does in the SQL editor.
fn editor_binding(
    id: TabId,
    list: Option<&OpenCompletion>,
    press: KeyPress,
) -> Option<Binding<Message>> {
    // Ctrl+Enter runs the statement, Ctrl+Shift+Enter the whole script.
    if press.key == Key::Named(key::Named::Enter) && press.modifiers.command() {
        return Some(Binding::Custom(Message::Run {
            tab: id,
            script: press.modifiers.shift(),
        }));
    }
    // iced asks for every key press, also while the editor has no focus.
    let focused = matches!(press.status, text_editor::Status::Focused { .. });
    if focused && let Some(message) = completion_key(list, &press) {
        return Some(Binding::Custom(Message::Completion(id.into(), message)));
    }
    if focused && list.is_some() && press.key == Key::Named(key::Named::Escape) {
        // The app closes the list; the editor would lose its focus.
        return None;
    }
    if let Some(redo) = undo_key(&press) {
        return Some(Binding::Custom(Message::UndoEdit { tab: id, redo }));
    }
    if press.key == Key::Named(key::Named::Tab) {
        // Tab indents; Shift+Tab, and Tab while the editor has no focus, are
        // left to the app, which moves the pane.
        return (focused && press.modifiers.is_empty())
            .then(|| Binding::Sequence(vec![Binding::Insert(' '); 4]));
    }
    Binding::from_key_press(press)
}

/// Whether a key press in a text editor asks to undo (`false`) or redo (`true`).
pub(super) fn undo_key(press: &KeyPress) -> Option<bool> {
    let focused = matches!(press.status, text_editor::Status::Focused { .. });
    if !focused || !press.modifiers.command() || press.modifiers.alt() {
        return None;
    }
    let shift = press.modifiers.shift();
    match press.key.to_latin(press.physical_key) {
        Some('z') => Some(shift),
        Some('y') if !shift => Some(true),
        _ => None,
    }
}

/// The SQL editor of a tab, so Tab can give it the focus.
pub fn editor_id(tab: TabId) -> iced::widget::Id {
    iced::widget::Id::from(format!("sql-editor-{tab}"))
}

fn editor<'a>(app: &'a App, id: TabId, dialect: Dialect, t: &'a SqlTab) -> Element<'a, Message> {
    let list = app.completion.as_ref().filter(|c| c.at == id.into());
    let editor = text_editor(&t.editor)
        .id(editor_id(id))
        .placeholder("-- Type your SQL here. Ctrl+Enter runs the statement under the cursor.")
        .on_action(move |action| Message::Editor(id, action))
        .key_binding(move |press: KeyPress| editor_binding(id, list, press))
        .font(style::MONO)
        .size(style::size::BODY)
        .height(Fill)
        .highlight_with::<SqlHighlighter>(dialect, highlight::format);
    with_suggestions(editor, list, app.motion)
}

/// `editor`, in the size and font of the SQL editor, with the list at its caret.
pub(super) fn with_suggestions<'a>(
    editor: impl Into<Element<'a, Message>>,
    list: Option<&'a OpenCompletion>,
    motion: Motion,
) -> Element<'a, Message> {
    let popup = list.map(|list| {
        let at = list.at;
        Popup {
            content: completion::view(list, motion).map(move |m| Message::Completion(at, m)),
            back: text_width(&list.found.typed, style::size::BODY, style::MONO),
            max_height: completion::MAX_HEIGHT,
            shown: motion.progress(Some(list.opened), 100),
        }
    });
    caret_popup(editor, popup)
}

// ---------------------------------------------------------------------------
// Data viewer
// ---------------------------------------------------------------------------

/// The header-click sort of a data tab, as a column of the shown result.
fn data_sort(t: &DataTab) -> Option<Sort> {
    let (name, descending) = t.sort.as_ref()?;
    let column = t
        .query
        .selected_result()?
        .columns
        .iter()
        .position(|c| &c.name == name)?;
    Some(Sort {
        column,
        descending: *descending,
    })
}

/// "+ Add row", or why rows of this table can't be edited.
fn edit_controls<'a>(
    app: &App,
    id: TabId,
    t: &DataTab,
    writes: bool,
    busy: bool,
) -> Element<'a, Message> {
    let editable = match app.rows_editable(id) {
        Ok(()) => Ok(!busy),
        // Most tables have a key: the button has its place already.
        Err(_) if writes && t.awaits_key() => Ok(false),
        Err(reason) => Err(reason),
    };
    match editable {
        Ok(now) => tooltip(
            button(text("+ Add row"))
                .style(style::secondary)
                .on_press_maybe(now.then_some(Message::Do(Action::AddRow(id)))),
            tip("Double-click a row to edit it; right-click for more"),
            tooltip::Position::Bottom,
        )
        .into(),
        Err(reason) => text(reason)
            .size(style::size::SMALL)
            .style(style::weak_text)
            .wrapping(text::Wrapping::None)
            .into(),
    }
}

/// The most room for the connection's name in the line about old rows.
const OLD_NAME: f32 = 120.0;

/// Says that the rows are from before other settings, on a line of its own:
/// next to the filters or the toolbar there is no room to read it. `say` makes
/// the text from the name of the connection.
fn outdated_line<'a>(
    app: &App,
    id: TabId,
    say: fn(&str) -> String,
) -> Option<Element<'a, Message>> {
    let conn = app.tab(id).filter(|_| app.rows_outdated(id))?.conn;
    let size = style::size::SMALL;
    let name = one_line(&app.conn_name(conn));
    let (name, _) = shorten_middle(&name, 1, OLD_NAME, size, style::SANS);
    Some(
        text(say(&name))
            .size(size)
            .style(style::caution_text)
            .into(),
    )
}

/// The place of that line. It is there without one too: what is below it would
/// lose its scrolling when the line comes.
fn above(line: Option<Element<'_, Message>>) -> Element<'_, Message> {
    match line {
        Some(line) => container(line)
            .padding(iced::Padding::ZERO.bottom(4))
            .into(),
        None => space().into(),
    }
}

/// The same for a data tab, with a button: the one next to the filters can be
/// outside a small window.
fn outdated_rows<'a>(app: &App, id: TabId, busy: bool) -> Option<Element<'a, Message>> {
    let writes = app.mode(app.tab(id)?.conn).allows_writes();
    let say = if writes {
        outdated_reason
    } else {
        loaded_before
    };
    let line = outdated_line(app, id, say)?;
    let refresh = button(text("⟳ Refresh").size(style::size::SMALL))
        .style(style::secondary)
        .padding([2, 8])
        .on_press_maybe((!busy).then_some(Message::Do(Action::ReloadData(id))));
    let line = row![refresh, line].spacing(8).align_y(Alignment::Center);
    Some(line.into())
}

/// The fields of a data tab, in the order Tab goes through them.
pub fn data_fields(tab: TabId) -> [iced::widget::Id; 3] {
    [
        clause_id(tab, Clause::Where),
        clause_id(tab, Clause::OrderBy),
        limit_id(tab),
    ]
}

fn limit_id(tab: TabId) -> iced::widget::Id {
    iced::widget::Id::from(format!("limit-{tab}"))
}

/// Below a field with something in it that nobody asked for yet.
const NOT_APPLIED: &str = "not applied yet, press Enter";

fn data_tab<'a>(app: &'a App, id: TabId, t: &'a DataTab) -> Element<'a, Message> {
    let reload = Message::Do(Action::ReloadData(id));
    let busy = t.query.shows_busy(app.motion.now);
    // A wider button can make the row higher, and move the rows in view.
    let loading = busy && !t.query.shows_rows();
    let outdated = outdated_rows(app, id, t.query.running);
    // The line about other settings goes first: it has this place, and says
    // what to do.
    let unapplied = t.unapplied();
    let mark = |not_run: bool, words| (not_run && outdated.is_none()).then_some(words);
    let filters = row![
        with_words_below(
            clause_input(app, id, Clause::Where, t, reload.clone()),
            mark(unapplied.filter, NOT_APPLIED),
        ),
        with_words_below(
            clause_input(app, id, Clause::OrderBy, t, reload.clone()),
            mark(unapplied.order_by, NOT_APPLIED),
        ),
        text("Limit"),
        with_words_below(
            text_input("", &t.limit)
                .id(limit_id(id))
                .on_input(move |v| Message::Limit(id, v))
                .on_submit(reload.clone())
                .width(90),
            mark(unapplied.limit, "not applied yet"),
        ),
        button(busy_label(loading, "⟳ Refresh", "Loading…", app.motion))
            .on_press_maybe((!busy).then_some(reload)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    // That line says why there is nothing to add then.
    let editable = app.rows_editable(id).is_ok();
    let writes = app
        .tab(id)
        .is_some_and(|tab| app.mode(tab.conn).allows_writes());
    let filters = if outdated.is_some() && writes {
        filters
    } else {
        filters.push(edit_controls(app, id, t, writes, busy))
    };

    let from_before = t.from_before().filter(|_| outdated.is_none());
    let content = column![filters]
        .push(outdated)
        .push(anim::progress_line(busy, app.motion))
        .spacing(6);
    let grid = query_results(
        app,
        id,
        &t.query,
        Some(&t.database),
        data_sort(t),
        editable,
        Some(TableBar {
            in_table: app
                .tab(id)
                .and_then(|tab| app.table_estimate(tab.conn, &t.database, &t.table)),
            from_before: from_before.map(|f| (f, t.note_shown(app.motion))),
        }),
    );
    let content = content.push(
        container(grid)
            .padding(2)
            .style(style::active_outline(app.active_pane() == ActivePane::Grid)),
    );
    pane_click(content, Message::PaneClicked(ActivePane::Grid))
}

// ---------------------------------------------------------------------------
// Results (shared by the SQL editor and the data viewer)
// ---------------------------------------------------------------------------

/// The line above a grid.
const RESULT_BAR: f32 = 28.0;

/// The place of a grid that is about to come, so that nothing moves then.
fn empty_grid<'a>() -> Element<'a, Message> {
    let header = container(space()).width(Fill).height(ROW_HEIGHT);
    column![
        space().height(RESULT_BAR),
        header.style(style::grid_header),
        space().height(Fill),
    ]
    .spacing(4)
    .into()
}

/// What the line above the rows of a table has more than that of a query.
#[derive(Clone, Copy)]
struct TableBar {
    /// About how many rows there are.
    in_table: Option<u64>,
    /// That these are not the rows of the fields, and how much that is there
    /// already.
    from_before: Option<(FromBefore, f32)>,
}

/// Between what is in that line.
const BAR_GAP: f32 = 8.0;

/// Something in that line.
struct Part<'a> {
    width: f32,
    /// Else it is left out when there is no room for it.
    needed: bool,
    view: Element<'a, Message>,
}

impl<'a> Part<'a> {
    fn text(words: String, needed: bool, bold: bool) -> Self {
        let font = if bold { style::BOLD } else { style::SANS };
        let view = text(words.clone()).font(font);
        Self {
            width: text_width(&words, style::size::BODY, font),
            needed,
            view: if bold {
                view.into()
            } else {
                view.style(style::weak_text).into()
            },
        }
    }
}

impl TableBar {
    /// The line, `width` wide, with `parts` from the left and the note at the
    /// right. The room for a note is always kept, so nothing moves when it comes.
    fn view(self, width: f32, parts: Vec<Part<'_>>) -> Element<'_, Message> {
        let note = |f: FromBefore| text_width(f.note(), style::size::SMALL, style::SANS);
        let note = note(FromBefore::Loading).max(note(FromBefore::NotApplied));
        let needed = parts.iter().filter(|p| p.needed);
        let mut left = width - note - needed.map(|p| p.width + BAR_GAP).sum::<f32>();
        let mut bar = row![].spacing(BAR_GAP).align_y(Alignment::Center);
        if left >= 0.0 || self.from_before.is_none() {
            for part in parts {
                if !part.needed {
                    let after = left - part.width - BAR_GAP;
                    if after < 0.0 {
                        continue;
                    }
                    left = after;
                }
                bar = bar.push(part.view);
            }
        }
        let note = self.from_before.map(|(from_before, shown)| {
            text(from_before.note())
                .size(style::size::SMALL)
                .wrapping(text::Wrapping::None)
                .style(move |theme| style::faded(style::caution_text(theme), shown))
        });
        bar.push(space().width(Fill)).push(note).height(Fill).into()
    }
}

fn query_results<'a>(
    app: &'a App,
    id: TabId,
    q: &'a QueryState,
    database: Option<&'a str>,
    sort: Option<Sort>,
    editable: bool,
    table: Option<TableBar>,
) -> Element<'a, Message> {
    let motion = app.motion;
    if !q.shows_rows() {
        if !q.shows_busy(motion.now) {
            return empty_grid();
        }
        // A big, calm "working" panel, so it is obvious the query runs.
        let elapsed = q.started.map(|s| s.elapsed()).unwrap_or_default();
        let pulse = motion.pulse(1400);
        let target = database
            .map(|d| format!("on {d}"))
            .unwrap_or_else(|| "without a default database".into());
        return center(
            column![
                anim::spinner(36.0, motion),
                text("Running query…").size(style::size::HEADING),
                text(format!("{:.1} s", elapsed.as_secs_f32()))
                    .size(style::size::TITLE)
                    .font(style::MONO),
                text(target)
                    .size(style::size::SMALL)
                    .style(move |t| style::faded(style::weak_text(t), 0.6 + 0.4 * pulse)),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .into();
    }

    // Everything below animates relative to the moment the query finished.
    let appear = motion.progress(q.finished, 350);
    let flash = 1.0 - motion.progress(q.finished, 1200);

    if let Some(e) = &q.error {
        let shake = motion.shake(q.finished, 500);
        let dialect = app
            .tab(id)
            .map_or(Dialect::MySql, |tab| app.dialect(tab.conn));
        let error_flash = 1.0 - motion.progress(q.finished, 900);
        return container(query_error::view(e, dialect, error_flash))
            .padding(iced::Padding {
                top: 0.0,
                bottom: 0.0,
                left: 8.0 + shake,
                right: 8.0 - shake,
            })
            .into();
    }
    let Some(rs) = q.selected_result() else {
        return text("No results yet. Run a query to see its results here.")
            .style(style::weak_text)
            .into();
    };

    let with_grid = move |bar: Element<'a, Message>| -> Element<'a, Message> {
        let bar = container(bar)
            .height(RESULT_BAR)
            .align_y(Alignment::Center)
            .padding([0, 6])
            .width(Fill)
            .style(style::flash(flash));

        let links = app.links(id);
        // The grid fades in and rises a few pixels.
        let scroll = q.scroll;
        let selection = app.selection_block(id);
        let font = app.grid_font();
        let grid = container(responsive(move |size| {
            result_grid(
                id,
                rs,
                scroll,
                sort,
                editable,
                selection.clone(),
                &links,
                font,
                size,
            )
        }))
        .padding(iced::Padding::ZERO.top(anim::lerp(10.0, 0.0, appear)))
        .style(style::fade_in(appear));

        column![bar, grid].spacing(4).into()
    };

    // `parts` can be asked for more than once: with every new width.
    let bar_of = move |parts: Box<dyn Fn() -> Vec<Part<'a>> + 'a>| -> Element<'a, Message> {
        match table {
            Some(table) => responsive(move |size| table.view(size.width, parts())).into(),
            None => row(parts().into_iter().map(|p| p.view))
                .spacing(BAR_GAP)
                .align_y(Alignment::Center)
                .into(),
        }
    };

    let mut choices = row![].spacing(BAR_GAP).align_y(Alignment::Center);
    if q.results.len() > 1 {
        let selected = q.selected.min(q.results.len() - 1);
        for i in 0..q.results.len() {
            choices = choices.push(
                button(text(format!("Result {}", i + 1)).size(style::size::BODY))
                    .style(style::toggle(i == selected))
                    .padding([3, 8])
                    .on_press(Message::SelectResult(id, i)),
            );
        }
        choices = choices.push(rule::vertical(1));
    }
    // The numbers count up from zero, which makes a fresh result stand out.
    let count = motion.progress(q.finished, 600);
    if q.shows_busy(motion.now) {
        let elapsed = q.started.map(|s| s.elapsed()).unwrap_or_default();
        let since = |doing: &str| format!("{doing}… {:.1} s", elapsed.as_secs_f32());
        let doing = match &q.doing {
            // "0 so far" tells nothing.
            Doing::Export(export) if export.rows == 0 => {
                format!("exporting all… {:.1} s", export.seconds())
            }
            // The time is first, so the rows do not move it when they count up.
            Doing::Export(export) => format!(
                "exporting all… {:.1} s, {} so far",
                export.seconds(),
                format::thousands(export.rows)
            ),
            Doing::Reload { .. } => since("loading"),
            _ => since("loading more"),
        };
        // A table tab has all that was asked for.
        let part = if matches!(q.doing, Doing::Reload { .. }) {
            ""
        } else {
            "First "
        };
        let count = format!("{part}{} row(s)", format::thousands(rs.rows.len() as u64));
        return with_grid(bar_of(Box::new(move || {
            vec![
                Part {
                    width: 14.0,
                    needed: true,
                    view: anim::spinner(14.0, motion),
                },
                Part::text(count.clone(), true, true),
                Part::text(doing.clone(), false, false),
            ]
        })));
    }
    let status = rs.has_rows().then(|| {
        // A part does not count up: more of it comes while scrolling.
        let count = if rs.truncated { 1.0 } else { count };
        let shown = (rs.rows.len() as f32 * count).round() as u64;
        let status = format!("{} row(s)", format::thousands(shown));
        if rs.truncated {
            format!("First {status}{}", app.about_more(id))
        } else {
            status
        }
    });
    let in_table = table.and_then(|t| t.in_table).filter(|_| rs.has_rows());
    let in_table = in_table.map(|n| format!("· ≈ {} in table", format::thousands(n)));
    let took = format!(
        "{} ms",
        (rs.elapsed.as_millis() as f32 * count).round() as u64
    );
    let bar = bar_of(Box::new(move || {
        let mut parts = Vec::new();
        parts.extend(status.clone().map(|s| Part::text(s, true, true)));
        parts.extend(in_table.clone().map(|s| Part::text(s, false, true)));
        parts.push(Part::text(took.clone(), false, false));
        if status.is_some() {
            let label = "Export…";
            parts.push(Part {
                width: text_width(label, style::size::BODY, style::SANS) + 16.0,
                needed: true,
                view: button(text(label).size(style::size::BODY))
                    .style(style::secondary)
                    .padding([3, 8])
                    .on_press(Message::OpenExport(id))
                    .into(),
            });
        }
        parts
    }));
    with_grid(choices.push(bar).height(Fill).into())
}

// ---------------------------------------------------------------------------
// Structure
// ---------------------------------------------------------------------------

fn structure_tab<'a>(
    app: &'a App,
    id: TabId,
    conn: ConnId,
    t: &'a StructureTab,
) -> Element<'a, Message> {
    let motion = app.motion;
    let s = match &t.structure {
        Load::Idle | Load::Loading => {
            return center(
                column![
                    anim::spinner(32.0, motion),
                    text(format!("Loading structure of {}.{}…", t.database, t.table)),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .into();
        }
        Load::Failed(e) => {
            let shake = motion.shake(t.loaded, 500);
            return container(
                container(text(e).style(style::error_text))
                    .padding(8)
                    .width(Fill)
                    .style(style::error_box(1.0 - motion.progress(t.loaded, 900))),
            )
            .padding(iced::Padding {
                top: 0.0,
                bottom: 0.0,
                left: 8.0 + shake,
                right: 8.0 - shake,
            })
            .into();
        }
        Load::Ready(s) => s,
    };

    let views = row([
        ("Columns", StructureView::Columns),
        ("Indexes", StructureView::Indexes),
        ("DDL", StructureView::Ddl),
        ("Info", StructureView::Info),
    ]
    .into_iter()
    .map(|(label, view)| {
        button(label)
            .style(style::toggle(t.view == view))
            .on_press(Message::StructureView(id, view))
            .into()
    }))
    .spacing(4);

    let body: Element<'_, Message> = match t.view {
        StructureView::Columns => {
            let columns = [
                table::column(header("Column"), |c: &ColumnInfo| {
                    text(&c.name).font(style::BOLD)
                }),
                table::column(header("Type"), |c: &ColumnInfo| {
                    text(&c.column_type).font(style::MONO)
                }),
                table::column(header("Null"), |c: &ColumnInfo| {
                    text(if c.nullable { "YES" } else { "NO" })
                }),
                table::column(header("Key"), |c: &ColumnInfo| text(&c.key)),
                table::column(header("Default"), |c: &ColumnInfo| match &c.default {
                    Some(d) => text(d),
                    None => text("NULL").font(style::ITALIC).style(style::weak_text),
                }),
                table::column(header("Extra"), |c: &ColumnInfo| text(&c.extra)),
                table::column(header("Comment"), |c: &ColumnInfo| {
                    text(&c.comment).style(style::weak_text)
                }),
            ];
            scrollable(table(columns, &s.columns).padding_x(10).padding_y(5))
                .direction(scrollable::Direction::Both {
                    vertical: scrollable::Scrollbar::default(),
                    horizontal: scrollable::Scrollbar::default(),
                })
                .height(Fill)
                .into()
        }
        StructureView::Indexes => {
            let columns = [
                table::column(header("Index"), |x: &IndexInfo| {
                    text(&x.name).font(style::BOLD)
                }),
                table::column(header("Unique"), |x: &IndexInfo| {
                    text(if x.unique { "✔" } else { "" })
                }),
                table::column(header("Type"), |x: &IndexInfo| text(&x.index_type)),
                table::column(header("Columns"), |x: &IndexInfo| {
                    text(x.columns.join(", ")).font(style::MONO)
                }),
            ];
            scrollable(table(columns, &s.indexes).padding_x(10).padding_y(5))
                .height(Fill)
                .into()
        }
        StructureView::Ddl => column![
            copy_button(app, CopyTarget::Ddl(id), "Copy DDL", Message::CopyDdl(id)),
            text_editor(&t.ddl)
                .on_action(move |action| Message::Ddl(id, action))
                .font(style::MONO)
                .size(style::size::BODY)
                .height(Fill)
                .highlight_with::<SqlHighlighter>(app.dialect(conn), highlight::format),
        ]
        .spacing(6)
        .into(),
        StructureView::Info => info_view(app, id, t),
    };

    // Switching views (and the first load) fades the content in.
    let appear = motion.progress(t.loaded, 300);
    let body = container(body)
        .padding(iced::Padding::ZERO.top(anim::lerp(8.0, 0.0, appear)))
        .style(style::fade_in(appear));

    column![views, rule::horizontal(1), body].spacing(6).into()
}

const INFO_LABEL_WIDTH: f32 = 170.0;

/// A table's properties, and its exact row count on request.
fn info_view<'a>(app: &'a App, id: TabId, t: &'a StructureTab) -> Element<'a, Message> {
    let p = match &t.props {
        Load::Idle | Load::Loading => {
            return row![anim::spinner(16.0, app.motion), text("Loading properties…")]
                .spacing(8)
                .align_y(Alignment::Center)
                .into();
        }
        Load::Failed(e) => return text(format!("✖ {e}")).style(style::error_text).into(),
        Load::Ready(p) => p,
    };
    let dash = || "—".to_string();
    let size = |n: Option<u64>| n.map(format::human_size).unwrap_or_else(dash);
    let opt = |s: &Option<String>| s.clone().filter(|s| !s.is_empty()).unwrap_or_else(dash);
    let estimate = p
        .rows_estimate
        .map(|n| format!("≈ {} (estimate)", format::thousands(n)))
        .unwrap_or_else(dash);
    let props: Vec<(&str, String)> = vec![
        (
            "Type",
            match p.kind {
                TableKind::Table => "Table",
                TableKind::View => "View",
                TableKind::SystemView => "System view",
            }
            .to_string(),
        ),
        ("Rows", estimate),
        ("Data size", size(p.data_length)),
        ("Index size", size(p.index_length)),
        ("Average row", size(p.avg_row_length)),
        (
            "Next auto increment",
            p.auto_increment.map(|n| n.to_string()).unwrap_or_else(dash),
        ),
        ("Engine", opt(&p.engine)),
        ("Row format", opt(&p.row_format)),
        ("Collation", opt(&p.collation)),
        ("Created", opt(&p.created)),
        ("Last updated", opt(&p.updated)),
        (
            "Comment",
            if p.comment.is_empty() {
                dash()
            } else {
                p.comment.clone()
            },
        ),
    ];
    let as_text = props
        .iter()
        .map(|(k, v)| format!("{k}\t{v}"))
        .collect::<Vec<_>>()
        .join("\n");

    // The rows line has the estimate, then the count on request.
    let count: Element<'a, Message> = match &t.count {
        CountState::Idle => button(text("Count exactly").size(style::size::SMALL))
            .style(style::secondary)
            .padding([2, 8])
            .on_press(Message::CountRows(id))
            .into(),
        CountState::Counting => row![
            anim::spinner(12.0, app.motion),
            text("Counting…")
                .size(style::size::SMALL)
                .style(style::weak_text),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        CountState::Done { rows, at } => row![
            text(format!("{} (counted at {at})", format::thousands(*rows))).font(style::BOLD),
            button(text("Count again").size(style::size::SMALL))
                .style(style::secondary)
                .padding([2, 8])
                .on_press(Message::CountRows(id)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
        CountState::Failed(e) => row![
            text(format!("✖ {e}")).style(style::error_text),
            button(text("Try again").size(style::size::SMALL))
                .style(style::secondary)
                .padding([2, 8])
                .on_press(Message::CountRows(id)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    };

    // The rows line gets the count next to the estimate.
    let mut count = Some(count);
    let mut list = column![].spacing(10);
    for (name, value) in props {
        let weak = value == "—";
        let mut shown = row![if weak {
            text(value).style(style::weak_text)
        } else {
            text(value)
        }]
        .spacing(12)
        .align_y(Alignment::Center);
        if name == "Rows"
            && let Some(count) = count.take()
        {
            shown = shown.push(count);
        }
        list = list.push(
            row![
                text(name).style(style::weak_text).width(INFO_LABEL_WIDTH),
                shown,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    column![
        button(text("Copy all").size(style::size::SMALL))
            .style(style::secondary)
            .padding([2, 8])
            .on_press(Message::Copy(as_text, "Table properties".into())),
        scrollable(list.padding(iced::Padding::ZERO.right(12))).height(Fill),
    ]
    .spacing(10)
    .into()
}

fn header<'a>(label: &'a str) -> Element<'a, Message> {
    text(label).font(style::BOLD).into()
}

#[cfg(test)]
mod tests {
    use iced::keyboard::{Key, Modifiers, key};
    use iced::widget::text_editor::{Binding, KeyPress, Status};

    use super::editor_binding;

    fn press(named: key::Named, modifiers: Modifiers) -> KeyPress {
        KeyPress {
            status: Status::Focused { is_hovered: false },
            ..unfocused(named, modifiers)
        }
    }

    fn unfocused(named: key::Named, modifiers: Modifiers) -> KeyPress {
        KeyPress {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            physical_key: key::Physical::Code(key::Code::Tab),
            modifiers,
            text: Some("\t".into()),
            status: Status::Active,
        }
    }

    #[test]
    fn tab_in_the_editor_indents_four_spaces() {
        let binding = editor_binding(1, None, press(key::Named::Tab, Modifiers::empty()));
        let Some(Binding::Sequence(steps)) = binding else {
            panic!("not a sequence: {binding:?}");
        };
        assert_eq!(steps.len(), 4);
        assert!(steps.iter().all(|b| matches!(b, Binding::Insert(' '))));
    }

    /// iced asks the binding for every key press, also without focus.
    #[test]
    fn tab_is_left_to_the_app_when_the_editor_has_no_focus() {
        let binding = editor_binding(1, None, unfocused(key::Named::Tab, Modifiers::empty()));
        assert!(binding.is_none(), "{binding:?}");
    }

    #[test]
    fn shift_tab_is_left_to_the_app() {
        let binding = editor_binding(1, None, press(key::Named::Tab, Modifiers::SHIFT));
        assert!(binding.is_none(), "{binding:?}");
    }
}
