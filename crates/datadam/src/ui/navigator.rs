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
use crate::ui::anim::{self, Dot};
use crate::ui::driver_icon::animal;
use crate::ui::icon::{Icon, icon};
use crate::ui::place::one_line;
use crate::ui::row_light::row_light;
use crate::ui::style;
use crate::ui::text_width::{shorten, shorten_middle};
use datadam_core::domain::{ConnId, ConnectionMode, DriverKind};
use datadam_core::domain::{TableInfo, TableKind};

const INDENT: f32 = 12.0;
const ROW_HEIGHT: f32 = 24.0;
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

/// The icons other than those of the connections.
const ICON: f32 = 14.0;
/// A server that says something else than a number as its version does not
/// get more room than this.
const VERSION_WIDTH: f32 = 80.0;
/// Delay between rows when a freshly loaded list fades in.
const STAGGER_MS: u64 = 18;
/// After this many rows the rest of the list appears at once.
const STAGGER_ROWS: usize = 25;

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

    let mut tree = column![];
    for cfg in &app.config.connections {
        let state = app.conns.get(&cfg.id).unwrap_or(&EMPTY);
        tree = tree.extend(connection_rows(
            app,
            cfg.id,
            cfg.display_name(),
            cfg.driver,
            state,
        ));
    }

    column![
        header,
        progress,
        scrollable(tree.padding(iced::Padding::ZERO.bottom(10)))
            .id(scroll_id())
            .height(Fill)
            .width(Fill),
    ]
    .spacing(4)
    .into()
}

fn connection_rows<'a>(
    app: &'a App,
    id: ConnId,
    name: String,
    driver: DriverKind,
    state: &'a ConnState,
) -> Vec<Element<'a, Message>> {
    let node = Node::Conn(id);
    let open = app.expanded.contains(&node);
    let dot = match &state.status {
        ConnStatus::Disconnected => Dot::Disconnected,
        ConnStatus::Connecting => Dot::Connecting,
        ConnStatus::Connected(_) => Dot::Connected,
        ConnStatus::Failed(_) => Dot::Failed,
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

    let mut rows = vec![tree_row(
        app,
        TreeRow {
            node: node.clone(),
            icon_x: CONNECTION_X,
            open: Some(open),
            label: label.spacing(NAME_GAP).align_y(Alignment::Center).into(),
            on_press: Message::Toggle(node),
            on_double_click: None,
            menu: Menu::Conn(id),
            shown: 1.0,
        },
    )];
    if !open {
        return rows;
    }

    match &state.status {
        ConnStatus::Disconnected => {}
        ConnStatus::Connecting => rows.push(busy(app, DATABASE_X, "Connecting…")),
        ConnStatus::Failed(e) => {
            rows.push(error(app, DATABASE_X, e, state.since));
            rows.push(indent(
                DATABASE_X,
                button(text("Try again").size(style::size::SMALL))
                    .style(style::secondary)
                    .on_press(Message::Do(Action::Connect(id)))
                    .into(),
            ));
        }
        ConnStatus::Connected(_) => rows.extend(database_rows(app, id, state)),
    }
    rows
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

fn database_rows<'a>(
    app: &'a App,
    conn: ConnId,
    state: &'a ConnState,
) -> Vec<Element<'a, Message>> {
    let dbs = match &state.databases {
        Load::Idle | Load::Loading => return vec![busy(app, DATABASE_X, "Loading databases…")],
        Load::Failed(e) => return vec![error(app, DATABASE_X, e, state.databases_loaded)],
        Load::Ready(dbs) => dbs,
    };
    let mut rows = Vec::new();
    for (i, db) in dbs.iter().enumerate() {
        let node = Node::Db(conn, db.clone());
        let open = app.expanded.contains(&node);
        let shown = appears(app, state.databases_loaded, i);
        let count = match state.tables.get(db) {
            Some(Load::Ready(tables)) => Some(aside(tables.len().to_string())),
            _ => None,
        };
        let icon = Some((Icon::Database, shown));
        let label = row![name_of(app, icon, db, style::SANS, String::new())].push(count);
        rows.push(tree_row(
            app,
            TreeRow {
                node: node.clone(),
                icon_x: DATABASE_X,
                open: Some(open),
                label: label.spacing(NAME_GAP).align_y(Alignment::Center).into(),
                on_press: Message::Toggle(node),
                on_double_click: None,
                menu: Menu::Db(conn, db.clone()),
                shown,
            },
        ));
        if open {
            rows.extend(table_rows(app, conn, db, state));
        }
    }
    rows
}

fn table_rows<'a>(
    app: &'a App,
    conn: ConnId,
    db: &'a str,
    state: &'a ConnState,
) -> Vec<Element<'a, Message>> {
    let loaded = state.tables_loaded.get(db).copied();
    match state.tables.get(db) {
        None | Some(Load::Idle) | Some(Load::Loading) => {
            vec![busy(app, TABLE_X, "Loading tables…")]
        }
        Some(Load::Failed(e)) => vec![error(app, TABLE_X, e, loaded)],
        Some(Load::Ready(list)) if list.is_empty() => vec![note(TABLE_X, "(no tables)")],
        Some(Load::Ready(list)) => list
            .iter()
            .enumerate()
            .map(|(i, t)| table_row(app, conn, db, t, loaded, i))
            .collect(),
    }
}

fn table_row<'a>(
    app: &'a App,
    conn: ConnId,
    db: &str,
    t: &'a TableInfo,
    loaded: Option<Instant>,
    index: usize,
) -> Element<'a, Message> {
    let icon = match t.kind {
        TableKind::Table => Icon::Table,
        TableKind::View | TableKind::SystemView => Icon::View,
    };
    let shown = appears(app, loaded, index);
    let mut tip_text = String::new();
    if let Some(engine) = &t.engine {
        tip_text.push_str(&format!("Engine: {engine}\n"));
    }
    if let Some(rows) = t.rows_estimate {
        tip_text.push_str(&format!("± {rows} rows\n"));
    }
    if !t.comment.is_empty() {
        tip_text.push_str(&t.comment);
    }
    let tip = tip_text.trim_end().to_string();
    let label = name_of(app, Some((icon, shown)), &t.name, style::SANS, tip);

    let node = Node::Table(conn, db.to_string(), t.name.clone());
    tree_row(
        app,
        TreeRow {
            node: node.clone(),
            icon_x: TABLE_X,
            open: None,
            label,
            on_press: Message::Select(node),
            on_double_click: Some(Message::Do(Action::OpenData {
                conn,
                database: db.to_string(),
                table: t.name.clone(),
            })),
            menu: Menu::Table(conn, db.to_string(), t.name.clone()),
            shown,
        },
    )
}

/// The name on a row, with its icon and strength before it, in the room that
/// the rest of the row leaves. It is shortened when it is too long, as a second
/// line would run into the next row; the tooltip then has all of it, above
/// `tip`.
fn name_of<'a>(
    app: &'a App,
    lead: Option<(Icon, f32)>,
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
            .push(lead.map(|(kind, alpha)| icon(kind, ICON, alpha)))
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
    label.height(ROW_HEIGHT).into()
}

/// Small text at the right of a row.
fn aside<'a>(content: String) -> Element<'a, Message> {
    text(content)
        .size(style::size::SMALL)
        .style(style::weak_text)
        .wrapping(text::Wrapping::None)
        .into()
}

/// How far a row is there that came with a list: the rows fade in one after
/// another.
fn appears(app: &App, loaded: Option<Instant>, index: usize) -> f32 {
    let delay = index.min(STAGGER_ROWS) as u64 * STAGGER_MS;
    app.motion.staggered(loaded, delay, 280)
}

/// How strong the highlight of a row is: 0 when it is not selected.
fn highlight(app: &App, node: &Node) -> f32 {
    if app.selected.as_ref() == Some(node) {
        app.motion.progress(app.selected_at, 180)
    } else {
        0.0
    }
}

/// One clickable line in the tree.
struct TreeRow<'a> {
    node: Node,
    icon_x: f32,
    /// With an arrow, unless it is `None`.
    open: Option<bool>,
    label: Element<'a, Message>,
    on_press: Message,
    on_double_click: Option<Message>,
    menu: Menu,
    /// Below 1 while it fades in and slides from the left.
    shown: f32,
}

fn tree_row<'a>(app: &App, line: TreeRow<'a>) -> Element<'a, Message> {
    let shown = line.shown;
    let arrow = line
        .open
        .map(|open| anim::arrow(open, app.toggled.get(&line.node).copied(), app.motion));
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
            left: start + anim::lerp(14.0, 0.0, shown),
            right: RIGHT,
            ..iced::Padding::ZERO
        })
        .height(ROW_HEIGHT)
        .width(Fill)
        .align_y(Alignment::Center)
        .style(move |theme| {
            let mut style = if selected {
                style::selected_row(highlight)(theme)
            } else {
                container::Style::default()
            };
            if shown < 1.0 {
                style.text_color = Some(theme.palette().text.scale_alpha(shown));
            }
            style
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

/// What is below a row and is not one itself, from `x` on.
fn indent(x: f32, content: Element<'_, Message>) -> Element<'_, Message> {
    row![space().width(x), content].into()
}

fn note<'a>(x: f32, msg: &str) -> Element<'a, Message> {
    indent(
        x,
        container(
            text(msg.to_string())
                .size(style::size::SMALL)
                .style(style::weak_text),
        )
        .padding([2, 0])
        .into(),
    )
}

/// "Working on it" line: a spinner with a gently pulsing label.
fn busy<'a>(app: &App, x: f32, msg: &str) -> Element<'a, Message> {
    let pulse = app.motion.pulse(1200);
    indent(
        x,
        container(
            row![
                anim::spinner(14.0, app.motion),
                text(msg.to_string())
                    .size(style::size::SMALL)
                    .style(move |t| style::faded(style::weak_text(t), 0.6 + 0.4 * pulse)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([3, 0])
        .into(),
    )
}

/// An error line that shakes when it appears.
fn error<'a>(app: &App, x: f32, msg: &str, since: Option<Instant>) -> Element<'a, Message> {
    let shake = app.motion.shake(since, 500);
    // The shake needs room at the left too.
    indent(
        x - 8.0,
        container(
            text(msg.to_string())
                .size(style::size::SMALL)
                .style(style::error_text),
        )
        .padding(iced::Padding {
            top: 2.0,
            bottom: 2.0,
            left: 8.0 + shake,
            right: RIGHT - shake,
        })
        .into(),
    )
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
