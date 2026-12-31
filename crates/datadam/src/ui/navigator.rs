//! Database Navigator: connections → databases → tables/views.
//! Everything is loaded lazily when you expand a node.

use std::sync::LazyLock;
use std::time::Instant;

use iced::mouse::Interaction;
use iced::widget::{
    button, column, container, mouse_area, responsive, row, rule, scrollable, space, text, tooltip,
};
use iced::{Alignment, Element, Fill, Font};

use crate::app::{Action, App, ConnState, ConnStatus, Load, Menu, Message, Node};
use crate::app::{ROW, RowKind, TreeRow};
use crate::ui::anim::{self, Dot};
use crate::ui::driver_icon::animal;
use crate::ui::icon::{Icon, icon};
use crate::ui::place::one_line;
use crate::ui::row_light::row_light;
use crate::ui::rows_at::{LineAt, RowAt, rows_at};
use crate::ui::style;
use crate::ui::text_width::{measure, shorten, shorten_lines, shorten_middle};
use datadam_core::domain::{ConnId, ConnectionMode, DriverKind};
use datadam_core::domain::{TableInfo, TableKind};

const INDENT: f32 = 12.0;
const ARROW: f32 = 12.0;
const GAP: f32 = 4.0;
/// Between the icon of a row and its name.
const NAME_GAP: f32 = 6.0;
/// The same after the icon of a connection, which has room for its dot.
const BADGE_GAP: f32 = 2.0;
/// The room at the left of a row, and at the right, where the scrollbar is.
const LEFT: f32 = 4.0;
const RIGHT: f32 = 12.0;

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
    let tree = responsive(move |room| {
        scrollable(container(tree(app, room.width)).padding(iced::Padding::ZERO.bottom(BOTTOM)))
            .id(scroll_id())
            .height(Fill)
            .width(Fill)
            .into()
    });
    column![header, progress, tree].spacing(4).into()
}

/// All rows, with the lines between the levels.
fn tree<'a>(app: &'a App, width: f32) -> Element<'a, Message> {
    let tree = app.tree(width);
    let lit = app.lit_level().map(RowKind::Node);
    let lines = tree.lines().into_iter().map(|line| {
        let row = &tree.rows[line.row];
        LineAt {
            // Under the middle of the arrow.
            x: icon_x(row.depth) - GAP - ARROW / 2.0,
            top: line.top,
            height: line.height,
            lit: lit.as_ref() == Some(&row.kind),
        }
    });
    let lines = lines.collect();
    let height = tree.height;
    let mut tables = Tables::default();
    let rows = tree.rows.into_iter().map(|row| RowAt {
        top: row.top,
        height: row.height,
        shown: row.shown,
        content: tree_row(app, row, width, &mut tables),
    });
    rows_at(rows.collect(), lines, height)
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

fn tree_row<'a>(
    app: &'a App,
    row: TreeRow,
    width: f32,
    tables: &mut Tables<'a>,
) -> Element<'a, Message> {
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
        RowKind::Error(e) => error(
            app,
            row.depth,
            width,
            e,
            failed_at(app, row.parent.as_ref()),
        ),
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
    let mut content = container(content);
    if selected {
        content = content.id(selected_id());
    }
    // The room at the left is inside, so the highlight spans the row.
    let content = content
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
    depth: usize,
    width: f32,
    error: String,
    since: Option<Instant>,
) -> Element<'a, Message> {
    let shake = app.motion.shake(since, 500);
    let (shown, _) = error_text(&error, depth, width);
    let shown = text(shown)
        .size(style::size::SMALL)
        .style(style::error_text)
        .wrapping(text::Wrapping::WordOrGlyph);
    // The shake needs room at the left too.
    container(explained(app, shown, error, tooltip::Position::Bottom))
        .padding(iced::Padding {
            left: icon_x(depth) + shake,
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

/// The selected row, so [`reveal_selected`] can find it.
fn selected_id() -> iced::widget::Id {
    iced::widget::Id::from("navigator-selected")
}

/// Where a view (from `view_top`, `view_height` high) must start to show a
/// row from `top` to `bottom`; `None` when it shows the row already.
pub(super) fn scroll_to_show(
    top: f32,
    bottom: f32,
    view_top: f32,
    view_height: f32,
) -> Option<f32> {
    if top < view_top {
        Some(top)
    } else if bottom > view_top + view_height {
        Some(bottom - view_height)
    } else {
        None
    }
}

/// Scrolls the navigator so the selected row is in view.
pub fn reveal_selected<T: Send + 'static>() -> iced::Task<T> {
    use iced::advanced::widget::Operation;
    use iced::advanced::widget::operation::{Outcome, Scrollable, scrollable};
    use iced::widget::operation::AbsoluteOffset;
    use iced::{Rectangle, Vector};

    #[derive(Default)]
    struct Reveal {
        /// The view's height, and the content's top and scroll offset.
        view: Option<(f32, f32, f32)>,
        row: Option<Rectangle>,
    }

    impl<T: 'static> Operation<T> for Reveal {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
            operate(self);
        }

        fn scrollable(
            &mut self,
            id: Option<&iced::widget::Id>,
            bounds: Rectangle,
            content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            if id == Some(&scroll_id()) {
                self.view = Some((bounds.height, content_bounds.y, translation.y));
            }
        }

        fn container(&mut self, id: Option<&iced::widget::Id>, bounds: Rectangle) {
            if id == Some(&selected_id()) {
                self.row = Some(bounds);
            }
        }

        fn finish(&self) -> Outcome<T> {
            let (Some((height, content_top, offset)), Some(row)) = (self.view, self.row) else {
                return Outcome::None;
            };
            let top = row.y - content_top;
            match scroll_to_show(top, top + row.height, offset, height) {
                Some(y) => Outcome::Chain(Box::new(scrollable::scroll_to(
                    scroll_id(),
                    AbsoluteOffset {
                        x: None,
                        y: Some(y),
                    },
                ))),
                None => Outcome::None,
            }
        }
    }

    iced::advanced::widget::operate(Reveal::default())
}

#[cfg(test)]
mod reveal_tests {
    use super::scroll_to_show;

    // A 100 px high view of the content from y = 50.
    #[test]
    fn a_row_in_view_needs_no_scroll() {
        assert_eq!(scroll_to_show(60.0, 84.0, 50.0, 100.0), None);
    }

    #[test]
    fn a_row_above_scrolls_up_to_it() {
        assert_eq!(scroll_to_show(20.0, 44.0, 50.0, 100.0), Some(20.0));
    }

    #[test]
    fn a_row_below_scrolls_down_until_it_fits() {
        assert_eq!(scroll_to_show(160.0, 184.0, 50.0, 100.0), Some(84.0));
    }
}
