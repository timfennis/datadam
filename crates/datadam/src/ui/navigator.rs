//! Database Navigator: connections → databases → tables/views.
//! Everything is loaded lazily when you expand a node.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem::discriminant;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

use iced::mouse::Interaction;
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{
    button, column, container, mouse_area, responsive, row, rule, scrollable, space, text, tooltip,
};
use iced::{Alignment, Element, Fill, Font, Size};

use crate::app::{Action, App, ConnState, ConnStatus, Load, Menu, Message, Node};
use crate::app::{ROW, RowKind, Tree, TreeRow};
use crate::ui::anim::{self, Dot};
use crate::ui::driver_icon::animal;
use crate::ui::focus::scroll_to_show;
use crate::ui::icon::{Icon, icon};
use crate::ui::place::one_line;
use crate::ui::row_light::row_light;
use crate::ui::rows_at::{LineAt, RowAt, rows_at};
use crate::ui::stays::{Settle, stays};
use crate::ui::style;
use crate::ui::text_width::{measure, shorten, shorten_lines, shorten_middle};
use crate::ui::thin_scroll::thin_scroll;
use datadam_core::domain::{ConnId, ConnectionMode, DriverKind};
use datadam_core::domain::{TableInfo, TableKind};

const INDENT: f32 = 12.0;
const ARROW: f32 = 12.0;
const GAP: f32 = 4.0;
/// Between the icon of a row and its name.
const NAME_GAP: f32 = 6.0;
/// The same after the icon of a connection, which has room for its dot.
const BADGE_GAP: f32 = 2.0;
/// The room at the left of a row, and at the right, where the scrollbar is. That
/// takes the mouse there, and not further to the left.
const LEFT: f32 = 4.0;
const RIGHT: f32 = 6.0;

/// Where the icons start on each level. A table has no arrow, so it can be
/// closer to its database.
const CONNECTION_X: f32 = LEFT + ARROW + GAP;
const DATABASE_X: f32 = CONNECTION_X + INDENT;
const TABLE_X: f32 = DATABASE_X + 8.0;

/// The same by the depth of a row.
fn icon_x(depth: usize) -> f32 {
    [CONNECTION_X, DATABASE_X, TABLE_X][depth.min(2)]
}

/// The icons other than those of the connections.
const ICON: f32 = 14.0;
/// A server that says something else than a number as its version does not
/// get more room than this.
const VERSION_WIDTH: f32 = 80.0;
/// An error has no more lines than this; the tooltip has all of it.
const ERROR_LINES: usize = 3;
/// Above and below an error.
const ERROR_SIDE: f32 = 2.0;
/// Below the last row.
const BOTTOM: f32 = 10.0;
/// Rows are drawn this far above and below the view: what the app knows of its
/// place can be a frame old.
const EXTRA: f32 = 10.0 * ROW;

/// State shown for connections that were never opened.
static EMPTY: LazyLock<ConnState> = LazyLock::new(ConnState::default);

pub fn view(app: &App) -> Element<'_, Message> {
    let header = row![
        text("Database Navigator")
            .font(style::BOLD)
            .size(style::size::HEADING),
        space().width(Fill),
        explained(
            app,
            button(text("+").size(style::size::HEADING))
                .style(style::flat)
                .padding([0, 8])
                .on_press(Message::ShowMenu(Menu::NewConnection)),
            "New connection",
            tooltip::Position::Bottom,
        ),
    ]
    .align_y(Alignment::Center);

    // A moving line under the header while any connection is busy.
    let busy = app.conns.values().any(ConnState::is_busy);
    let progress = anim::progress_line(busy, app.motion);

    if app.config.connections.is_empty() {
        return column![
            header,
            rule::horizontal(1),
            text("No connections yet.\nClick + to add one.").style(style::weak_text),
        ]
        .spacing(6)
        .into();
    }

    // The height of an error depends on the width.
    let tree = responsive(move |room| tree(app, room));
    column![header, progress, tree].spacing(4).into()
}

/// Where a view of a tree starts, limited to what the tree has: it can have
/// become shorter since `top` was right.
fn limit_top(top: f32, tree_height: f32, view_height: f32) -> f32 {
    top.min(tree_height + BOTTOM - view_height).max(0.0)
}

/// The rows in view, with the lines between the levels, in something that
/// scrolls as if all rows are there. Over it are the rows that stay.
fn tree<'a>(app: &'a App, room: Size) -> Element<'a, Message> {
    let mut tree = app.tree(room.width);
    let lit = app.lit_level().map(RowKind::Node);
    let line_of = |row: &TreeRow, top, height| LineAt {
        // Under the middle of the arrow.
        x: icon_x(row.depth) - GAP - ARROW / 2.0,
        top,
        height,
        lit: lit.as_ref() == Some(&row.kind),
    };
    let lines = tree.lines().into_iter();
    let lines = lines.map(|l| line_of(&tree.rows[l.row], l.top, l.height));
    let lines = lines.collect();
    let height = tree.height;
    let mut tables = Tables::default();
    let settles = app.nav_settles(&tree);
    let at_most = settles.map_or(f32::INFINITY, |(at_most, _)| at_most);
    let top = limit_top(app.nav_view.top.min(at_most), height, room.height);

    // iced scrolls by whole pixels.
    let pinned = tree.pinned(top.round());
    let stay = pinned.iter().enumerate().map(|(i, (row, at))| {
        let row = &tree.rows[*row];
        // The lines of the levels above it, which are those before it.
        let above = pinned[..i].iter().map(|(row, _)| &tree.rows[*row]);
        let lines = above.map(|row| line_of(row, 0.0, ROW)).collect();
        let content = RowAt {
            key: row_key(row),
            top: 0.0,
            height: ROW,
            shown: ROW,
            content: tree_row(app, row.clone(), &mut Tables::default()),
        };
        (*at, rows_at(vec![content], lines, ROW))
    });
    let stay = stay.collect();

    let in_view = tree.in_view(top - EXTRA, room.height + 2.0 * EXTRA);
    let rows = tree.rows.drain(in_view).map(|row| RowAt {
        key: row_key(&row),
        top: row.top,
        height: row.height,
        shown: row.shown,
        content: tree_row(app, row, &mut tables),
    });
    let rows = rows_at(rows.collect(), lines, height);
    let rows = scrollable(container(rows).padding(iced::Padding::ZERO.bottom(BOTTOM)))
        .direction(Direction::Vertical(Scrollbar::hidden()))
        .id(scroll_id())
        .on_scroll(Message::NavigatorScrolled)
        .height(Fill)
        .width(Fill);
    let settle = settles.map(|(at_most, last)| Settle {
        at_most,
        done: last.then_some(Message::NavigatorSettled),
    });
    thin_scroll(stays(rows, stay, settle), app.motion.enabled)
}

/// What makes a row the same one after the rows above it came or went.
fn row_key(row: &TreeRow) -> u64 {
    let mut key = DefaultHasher::new();
    match &row.kind {
        RowKind::Node(node) => node.hash(&mut key),
        // There is at most one of each kind below a node.
        other => (&row.parent, discriminant(other)).hash(&mut key),
    }
    key.finish()
}

/// Finds what is known of each table, in the order of the rows, without going
/// through the whole list for each.
#[derive(Default)]
struct Tables<'a> {
    of: Option<Node>,
    left: std::slice::Iter<'a, TableInfo>,
}

impl<'a> Tables<'a> {
    fn find(&mut self, app: &'a App, database: &Option<Node>, name: &str) -> Option<&'a TableInfo> {
        if self.of != *database {
            self.of = database.clone();
            let list = match database {
                Some(Node::Db(conn, db)) => app.conns.get(conn).and_then(|s| s.tables.get(db)),
                _ => None,
            };
            self.left = match list {
                Some(Load::Ready(tables)) => tables.iter(),
                _ => [].iter(),
            };
        }
        self.left.find(|t| t.name == name)
    }
}

fn tree_row<'a>(app: &'a App, row: TreeRow, tables: &mut Tables<'a>) -> Element<'a, Message> {
    let x = icon_x(row.depth);
    match row.kind {
        RowKind::Node(Node::Conn(id)) => connection_row(app, id),
        RowKind::Node(Node::Db(conn, db)) => database_row(app, conn, db),
        RowKind::Node(Node::Table(conn, db, name)) => {
            let known = tables.find(app, &row.parent, &name);
            table_row(app, conn, db, name, known)
        }
        RowKind::Busy(what) => busy(app, x, what),
        RowKind::Note(what) => note(x, what),
        RowKind::Error { all, shown } => {
            let since = failed_at(app, row.parent.as_ref());
            error(app, x, all, shown, since)
        }
        RowKind::Retry(id) => indent(
            x,
            button(text("Try again").size(style::size::SMALL))
                .style(style::secondary)
                .on_press(Message::Do(Action::Connect(id))),
        ),
    }
}

/// When the error below a node came.
fn failed_at(app: &App, node: Option<&Node>) -> Option<Instant> {
    match node? {
        Node::Conn(id) => {
            let state = app.conns.get(id)?;
            match state.status {
                ConnStatus::Failed(_) => state.since,
                _ => state.databases_failed,
            }
        }
        Node::Db(id, db) => app.conns.get(id)?.tables_failed.get(db).copied(),
        Node::Table(..) => None,
    }
}

fn connection_row(app: &App, id: ConnId) -> Element<'_, Message> {
    let Some(config) = app.config.get(id) else {
        return space().into();
    };
    let (name, driver) = (config.display_name(), config.driver);
    let state = app.conns.get(&id).unwrap_or(&EMPTY);
    let node = Node::Conn(id);
    let dot = match &state.status {
        ConnStatus::Disconnected => None,
        ConnStatus::Connecting => Some(Dot::Connecting),
        ConnStatus::Connected(_) => Some(Dot::Connected),
        ConnStatus::Failed(_) => Some(Dot::Failed),
    };
    let behind = style::behind_row(highlight(app, &node));
    let badge = explained(
        app,
        anim::status_badge(animal(driver), dot, state.since, app.motion, behind),
        status_tip(driver, &state.status),
        tooltip::Position::Bottom,
    );
    let mut label =
        row![row![badge, name_of(app, None, &name, style::BOLD, String::new())].spacing(BADGE_GAP)];
    if let ConnStatus::Connected(info) = &state.status {
        let (version, _) = shorten(
            &one_line(info.number()),
            VERSION_WIDTH,
            style::size::SMALL,
            style::SANS,
        );
        label = label.push(aside(version));
    }
    // Only the icon here, where room is short; the tooltip says what it means.
    let mode = match app.mode(id) {
        ConnectionMode::ReadOnly => Some((
            Icon::Lock,
            "Read only: writing SQL and row edits are refused",
        )),
        ConnectionMode::Cautious => Some((Icon::Caution, "Cautious: asks before changing data")),
        ConnectionMode::Normal => None,
    };
    if let Some((mark, explanation)) = mode {
        label = label.push(explained(
            app,
            icon(mark, ICON, 1.0),
            explanation,
            tooltip::Position::Bottom,
        ));
    }

    node_row(
        app,
        NodeRow {
            node: node.clone(),
            icon_x: CONNECTION_X,
            arrow: true,
            label: label.spacing(NAME_GAP).align_y(Alignment::Center).into(),
            on_press: Message::Toggle(node),
            on_double_click: None,
            menu: Menu::Conn(id),
        },
    )
}

/// What the tooltip of the icon says, so the status does not depend on colour.
pub fn status_tip(driver: DriverKind, status: &ConnStatus) -> String {
    let driver = driver.label();
    match status {
        ConnStatus::Disconnected => format!("{driver}, not connected"),
        ConnStatus::Connecting => format!("{driver}, connecting"),
        ConnStatus::Connected(info) => format!("{}, connected", info.label()),
        ConnStatus::Failed(_) => format!("{driver}, connection failed"),
    }
}

fn database_row(app: &App, conn: ConnId, db: String) -> Element<'_, Message> {
    let count = match app.conns.get(&conn).and_then(|s| s.tables.get(&db)) {
        Some(Load::Ready(tables)) => Some(aside(tables.len().to_string())),
        _ => None,
    };
    let icon = Some(Icon::Database);
    let label = row![name_of(app, icon, &db, style::SANS, String::new())].push(count);
    let node = Node::Db(conn, db.clone());
    node_row(
        app,
        NodeRow {
            node: node.clone(),
            icon_x: DATABASE_X,
            arrow: true,
            label: label.spacing(NAME_GAP).align_y(Alignment::Center).into(),
            on_press: Message::Toggle(node),
            on_double_click: None,
            menu: Menu::Db(conn, db),
        },
    )
}

fn table_row<'a>(
    app: &'a App,
    conn: ConnId,
    db: String,
    name: String,
    known: Option<&'a TableInfo>,
) -> Element<'a, Message> {
    let icon = match known.map(|t| &t.kind) {
        Some(TableKind::View | TableKind::SystemView) => Icon::View,
        Some(TableKind::Table) | None => Icon::Table,
    };
    let mut tip_text = String::new();
    if let Some(engine) = known.and_then(|t| t.engine.as_ref()) {
        tip_text.push_str(&format!("Engine: {engine}\n"));
    }
    if let Some(rows) = known.and_then(|t| t.rows_estimate) {
        tip_text.push_str(&format!("± {rows} rows\n"));
    }
    if let Some(t) = known {
        tip_text.push_str(&t.comment);
    }
    let tip = tip_text.trim_end().to_string();
    let label = name_of(app, Some(icon), &name, style::SANS, tip);

    let node = Node::Table(conn, db.clone(), name.clone());
    node_row(
        app,
        NodeRow {
            node: node.clone(),
            icon_x: TABLE_X,
            arrow: false,
            label,
            on_press: Message::Select(node),
            on_double_click: Some(Message::Do(Action::OpenData {
                conn,
                database: db.clone(),
                table: name.clone(),
            })),
            menu: Menu::Table(conn, db, name),
        },
    )
}

/// The name on a row, with its icon before it, in the room that the rest
/// of the row leaves. It is shortened when it is too long, as a second
/// line would run into the next row; the tooltip then has all of it, above
/// `tip`.
fn name_of<'a>(
    app: &'a App,
    lead: Option<Icon>,
    name: &str,
    font: Font,
    tip: String,
) -> Element<'a, Message> {
    let name = one_line(name);
    let label = responsive(move |room| {
        let size = style::size::BODY;
        let taken = if lead.is_some() { ICON + NAME_GAP } else { 0.0 };
        let (shown, cut) = shorten_middle(&name, 1, room.width - taken, size, font);
        let mut tip = tip.clone();
        if cut {
            tip = format!("{name}\n{tip}").trim_end().to_string();
        }
        let shown = text(shown).size(size).font(font);
        let label = row![]
            .push(lead.map(|kind| icon(kind, ICON, 1.0)))
            .push(shown.wrapping(text::Wrapping::None))
            .spacing(NAME_GAP)
            .align_y(Alignment::Center);
        let label = if tip.is_empty() {
            label.into()
        } else {
            explained(app, label, tip, tooltip::Position::Right)
        };
        container(label).center_y(Fill).into()
    });
    label.height(ROW).into()
}

/// Small text at the right of a row.
fn aside<'a>(content: String) -> Element<'a, Message> {
    text(content)
        .size(style::size::SMALL)
        .style(style::weak_text)
        .wrapping(text::Wrapping::None)
        .into()
}

/// How strong the highlight of a row is: 0 when it is not selected.
fn highlight(app: &App, node: &Node) -> f32 {
    if app.selected.as_ref() == Some(node) {
        app.motion.progress(app.selected_at, 180)
    } else {
        0.0
    }
}

/// A row with a node, which can be clicked.
struct NodeRow<'a> {
    node: Node,
    icon_x: f32,
    /// Whether it can open.
    arrow: bool,
    label: Element<'a, Message>,
    on_press: Message,
    on_double_click: Option<Message>,
    menu: Menu,
}

fn node_row<'a>(app: &App, line: NodeRow<'a>) -> Element<'a, Message> {
    let arrow = line
        .arrow
        .then(|| anim::arrow(app.arrow_turned(&line.node)));
    let start = match arrow {
        Some(_) => line.icon_x - GAP - ARROW,
        None => line.icon_x,
    };
    let content = row![]
        .push(arrow)
        .push(line.label)
        .spacing(GAP)
        .align_y(Alignment::Center);

    let selected = app.selected.as_ref() == Some(&line.node);
    let highlight = highlight(app, &line.node);
    // The room at the left is inside, so the highlight spans the row.
    let content = container(content)
        .padding(iced::Padding {
            left: start,
            right: RIGHT,
            ..iced::Padding::ZERO
        })
        .height(ROW)
        .width(Fill)
        .align_y(Alignment::Center)
        .style(move |theme| {
            if selected {
                style::selected_row(highlight)(theme)
            } else {
                container::Style::default()
            }
        });
    let mut area = mouse_area(row_light(content))
        .on_press(line.on_press)
        .on_right_press(Message::ShowMenu(line.menu))
        .interaction(Interaction::Pointer);
    if let Some(msg) = line.on_double_click {
        area = area.on_double_click(msg);
    }
    area.into()
}

/// A row that is not a node, from `x` on.
fn indent<'a>(x: f32, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let content = row![space().width(x), content.into()];
    container(content).center_y(Fill).into()
}

fn note<'a>(x: f32, msg: &'static str) -> Element<'a, Message> {
    let msg = text(msg).size(style::size::SMALL).style(style::weak_text);
    indent(x, msg.wrapping(text::Wrapping::None))
}

/// "Working on it" line: a spinner with a gently pulsing label.
fn busy<'a>(app: &App, x: f32, msg: &'static str) -> Element<'a, Message> {
    let pulse = app.motion.pulse(1200);
    let msg = text(msg)
        .size(style::size::SMALL)
        .style(move |t| style::faded(style::weak_text(t), 0.6 + 0.4 * pulse))
        .wrapping(text::Wrapping::None);
    let content = row![anim::spinner(14.0, app.motion), msg]
        .spacing(8)
        .align_y(Alignment::Center);
    indent(x, content)
}

/// As much of an error as its row shows, and how high that is, in a tree of
/// this width.
pub(crate) fn error_text(error: &str, depth: usize, width: f32) -> (String, f32) {
    let room = (width - icon_x(depth) - RIGHT).max(0.0);
    let size = style::size::SMALL;
    let error = one_line(error);
    let (shown, _) = shorten_lines(&error, ERROR_LINES, room, size, style::SANS);
    let height = measure(&shown, size, style::SANS, room).height;
    // Whole pixels, so the rows below it stay sharp.
    (shown, (height + 2.0 * ERROR_SIDE).ceil().max(ROW))
}

/// An error line that shakes when it appears.
fn error<'a>(
    app: &App,
    x: f32,
    all: String,
    shown: String,
    since: Option<Instant>,
) -> Element<'a, Message> {
    let shake = app.motion.shake(since, 500);
    let shown = text(shown)
        .size(style::size::SMALL)
        .style(style::error_text)
        .wrapping(text::Wrapping::WordOrGlyph);
    // The shake needs room at the left too.
    container(explained(app, shown, all, tooltip::Position::Bottom))
        .padding(iced::Padding {
            left: x + shake,
            right: RIGHT - shake,
            ..iced::Padding::ZERO
        })
        .center_y(Fill)
        .into()
}

/// Content with a tooltip, but not while a menu or a dialog is open: a tooltip
/// is on top of everything, and it stays until the mouse moves.
pub(super) fn explained<'a>(
    app: &App,
    content: impl Into<Element<'a, Message>>,
    explanation: impl text::IntoFragment<'a>,
    position: tooltip::Position,
) -> Element<'a, Message> {
    if app.menu.is_some() || app.modal_open() {
        return content.into();
    }
    tooltip(content, tip(explanation), position).into()
}

pub fn tip<'a, M: 'a>(content: impl text::IntoFragment<'a>) -> Element<'a, M> {
    // A name can be one very long word.
    let content = text(content).wrapping(text::Wrapping::WordOrGlyph);
    container(content.size(style::size::SMALL))
        .padding([4, 8])
        .max_width(600)
        .style(style::popup)
        .into()
}

fn scroll_id() -> iced::widget::Id {
    iced::widget::Id::from("navigator-scroll")
}

/// Scrolls until a row is in view.
pub(crate) struct Reveal {
    /// As it is when nothing folds anymore, in any width. iced keeps an offset
    /// below the end of what it scrolls, and goes on to it while that grows,
    /// until the user scrolls.
    pub tree: Tree,
    /// Which of its rows.
    pub row: usize,
    /// How much of the top of the view is covered when it is there.
    pub covered: f32,
    /// Only when the view shows a part of one of these, from top to bottom.
    pub seen_at: Option<Vec<(f32, f32)>>,
    /// The offset that was last asked in this way.
    pub asked: Arc<Mutex<f32>>,
}

/// The heights and the offset are those of the moment that it happens: the app
/// can know older ones.
pub(crate) fn reveal(reveal: Reveal) -> iced::Task<Message> {
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::{Outcome, Scrollable};
    use iced::widget::operation::AbsoluteOffset;
    use iced::{Rectangle, Vector};

    struct Scroll {
        to: Reveal,
        done: bool,
    }

    impl Operation<Message> for Scroll {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            content: Rectangle,
            translation: Vector,
            state: &mut dyn Scrollable,
        ) {
            if id != Some(&scroll_id()) {
                return;
            }
            let Reveal {
                tree,
                row,
                covered,
                seen_at,
                asked,
            } = &mut self.to;
            let mut asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(places) = seen_at {
                // On its way to the offset that was asked, or where the user is.
                let end = (content.height - bounds.height).max(0.0);
                let on_its_way = (translation.y - asked.min(end)).abs() < 1.0;
                let goes_to = if on_its_way { *asked } else { translation.y };
                let seen = |(top, bottom): &(f32, f32)| {
                    [translation.y, goes_to]
                        .iter()
                        .any(|from| *bottom > from + *covered && *top < from + bounds.height)
                };
                if !places.iter().any(seen) {
                    return;
                }
            }
            tree.fit(bounds.width);
            let row = &tree.rows[*row];
            let (top, bottom) = (row.top - *covered, row.top + row.height);
            let from = limit_top(translation.y, tree.height, bounds.height);
            // Also when it stays: iced can still have an offset below the end
            // from before, and would go there when a list opens.
            let to = scroll_to_show(top, bottom, from, bounds.height);
            *asked = to.unwrap_or(translation.y);
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(*asked),
            });
            self.done = true;
        }

        fn finish(&self) -> Outcome<Message> {
            if self.done {
                Outcome::Some(Message::NavigatorRevealed)
            } else {
                Outcome::None
            }
        }
    }

    iced::advanced::widget::operate(Scroll {
        to: reveal,
        done: false,
    })
}
