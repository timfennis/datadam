//! What the rows of the navigator show, and where.

mod window;

use std::time::Duration;

use datadam::app::{App, ConnStatus, Message, Node};
use datadam::ui::icon::Icon;
use datadam::ui::navigator::status_tip;
use datadam::ui::style;
use datadam::worker::Response;
use datadam_core::domain::{ConnId, ConnectionConfig, ConnectionMode, DriverKind};
use datadam_core::domain::{ServerInfo, TableInfo, TableKind};
use iced::{Color, Event, Point, Rectangle, Theme, mouse};
use iced_test::selector::Candidate;
use window::Window;

const SIZE: (f32, f32) = (1280.0, 800.0);
/// The smallest window `main.rs` allows.
const SMALLEST: (f32, f32) = (800.0, 500.0);
const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

fn app() -> App {
    let mut app = App::new(datadam_core::testing::ports());
    app.motion.enabled = false;
    app
}

fn add(app: &mut App, name: &str, mode: ConnectionMode) -> ConnId {
    let mut connection = ConnectionConfig::new(DriverKind::MySql);
    connection.name = name.into();
    connection.password = "secret".into();
    connection.mode = mode;
    let id = connection.id;
    app.config.upsert(connection);
    id
}

fn info() -> ServerInfo {
    ServerInfo {
        version: "8.0.42-0ubuntu0.22.04.1".into(),
        flavor: DriverKind::MySql,
    }
}

/// An app with one connection, which is not open in the tree.
fn connected(name: &str, mode: ConnectionMode) -> (App, ConnId) {
    let mut app = app();
    let id = add(&mut app, name, mode);
    let _ = app.update(Message::Worker(Response::Connected(id, Ok(info()))));
    // It would lie over other things.
    app.toasts.clear();
    (app, id)
}

fn database(id: ConnId, name: &str) -> Node {
    Node::Db(id, name.into())
}

fn load_databases(app: &mut App, id: ConnId, names: &[&str]) {
    let names = names.iter().map(|n| n.to_string()).collect();
    let _ = app.update(Message::Worker(Response::Databases(id, Ok(names))));
}

fn load_tables(app: &mut App, id: ConnId, database: &str) {
    let tables = [
        ("address", TableKind::Table),
        ("customer", TableKind::Table),
        ("sales", TableKind::View),
    ];
    load_these(app, id, database, &tables);
}

fn load_these(app: &mut App, id: ConnId, database: &str, tables: &[(&str, TableKind)]) {
    let table = |(name, kind): &(&str, TableKind)| TableInfo {
        name: name.to_string(),
        kind: kind.clone(),
        engine: None,
        rows_estimate: None,
        comment: String::new(),
    };
    let tables = tables.iter().map(table).collect();
    let loaded = Response::Tables(id, database.into(), Ok(tables));
    let _ = app.update(Message::Worker(loaded));
}

/// With the connection "Shop" and its database "orders" open.
fn open_tree() -> (Window, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["audit", "orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    load_tables(&mut app, id, "orders");
    (Window::new(app, SIZE), id)
}

fn icon(window: &mut Window, icon: Icon) -> Rectangle {
    window
        .with_id(icon.id())
        .unwrap_or_else(|| panic!("no {icon:?}"))
}

/// The width of the navigator, up to where the next pane starts.
fn navigator_width(window: &Window) -> f32 {
    let layout = window.app.panes.layout();
    let regions = layout.pane_regions(3.0, 0.0, window.size);
    let first = regions.values().find(|r| r.x == 0.0).expect("a pane");
    first.width
}

fn near(seen: [u8; 3], color: Color) -> bool {
    let color = color.into_rgba8();
    (0..3).all(|i| seen[i].abs_diff(color[i]) < 8)
}

#[test]
fn a_connection_shows_its_version_and_no_line_below() {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let mut window = Window::new(app, SIZE);
    let name = window.bounds("Shop").expect("the name");
    let version = window.bounds("8.0.42").expect("the version");
    assert!((version.center_y() - name.center_y()).abs() < 2.0);
    assert!(version.x > name.x + name.width);
    assert!(!window.shows(&info().label()));
    // The next row is right below it.
    let connection = icon(&mut window, Icon::MySql).center_y();
    let database = icon(&mut window, Icon::Database).center_y();
    assert!((database - connection - 24.0).abs() < 0.1);
}

#[test]
fn a_database_counts_its_tables_and_views_once_loaded() {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    let mut window = Window::new(app, SIZE);
    for count in ["0", "3"] {
        assert!(!window.shows(count), "{count}");
    }
    load_tables(&mut window.app, id, "orders");
    let count = window.bounds("3").expect("the count");
    let name = window.bounds("orders").expect("the name");
    assert!((count.center_y() - name.center_y()).abs() < 2.0);
    // Also when it is closed again, and at the right like the version.
    let _ = window.app.update(Message::Toggle(database(id, "orders")));
    assert!(!window.shows("address"));
    let count = window.bounds("3").expect("the count");
    let version = window.bounds("8.0.42").expect("the version");
    let right = |r: Rectangle| r.x + r.width;
    assert!((right(count) - right(version)).abs() < 0.5);
}

#[test]
fn the_tooltip_of_the_icon_names_type_version_and_status() {
    let info = ServerInfo {
        version: "8.0.42".into(),
        ..info()
    };
    for (status, tip) in [
        (ConnStatus::Connected(info), "MySQL 8.0.42, connected"),
        (ConnStatus::Connecting, "MySQL, connecting"),
        (
            ConnStatus::Failed("no route".into()),
            "MySQL, connection failed",
        ),
        (ConnStatus::Disconnected, "MySQL, not connected"),
    ] {
        assert_eq!(status_tip(DriverKind::MySql, &status), tip);

        // And there is a tooltip on the icon.
        let mut app = app();
        let id = add(&mut app, "Shop", ConnectionMode::Normal);
        app.conns.entry(id).or_default().status = status;
        let mut window = Window::new(app, SIZE);
        let at = icon(&mut window, Icon::MySql);
        let below = Rectangle {
            y: at.y + 30.0,
            width: 60.0,
            height: 20.0,
            ..at
        };
        let without = window.pixels(&Theme::Light, 1.0).part(below);
        window.move_to(at.center());
        let with = window.pixels(&Theme::Light, 1.0).part(below);
        assert!(with != without, "{tip}");
    }
}

#[test]
fn each_level_is_12_further_in() {
    let (mut window, _) = open_tree();
    let connection = icon(&mut window, Icon::MySql).x;
    let database = icon(&mut window, Icon::Database).x;
    assert_eq!(database - connection, 12.0);
    // A table has no arrow, and no empty room for one.
    assert_eq!(icon(&mut window, Icon::Table).x - database, 8.0);
    assert_eq!(icon(&mut window, Icon::View).x - database, 8.0);
}

#[test]
fn a_long_name_keeps_the_version_and_the_mark_whole() {
    let long = "Shop production EU west 1, the replica for the monthly reports";
    for (mode, mark) in [
        (ConnectionMode::Normal, None),
        (ConnectionMode::Cautious, Some(Icon::Caution)),
        (ConnectionMode::ReadOnly, Some(Icon::Lock)),
    ] {
        let (mut app, id) = connected(long, mode);
        let _ = app.update(Message::Toggle(Node::Conn(id)));
        load_databases(&mut app, id, &[long]);
        let _ = app.update(Message::Toggle(database(id, long)));
        load_tables(&mut app, id, long);
        let mut window = Window::new(app, SMALLEST);
        let end = navigator_width(&window);
        let names = window.select(|candidate: Candidate<'_>| match candidate {
            Candidate::Text {
                content, bounds, ..
            } if content.starts_with('S') && content.contains('…') => Some(bounds),
            _ => None,
        });
        // Those of the connection and of the database.
        assert_eq!(names.len(), 2, "{mode:?}");
        for (name, label) in names.into_iter().zip(["8.0.42", "3"]) {
            let all = window.bounds(label).expect("the text at the right");
            let seen = window.visible(label).expect("it is on screen");
            assert!((all.width - seen.width).abs() < 0.1, "{all:?}, {seen:?}");
            assert!((all.center_y() - name.center_y()).abs() < 2.0, "{label}");
            assert!(name.width > 20.0, "{label}: {name:?}");
            assert!(name.x + name.width <= all.x, "{label}: {name:?}, {all:?}");
            assert!(all.x + all.width < end, "{label}: {all:?}");
        }
        let Some(mark) = mark else { continue };
        let mark = icon(&mut window, mark);
        let version = window.bounds("8.0.42").unwrap();
        assert!(version.x + version.width <= mark.x, "{version:?}, {mark:?}");
        assert!(mark.width > 10.0 && mark.x + mark.width < end, "{mark:?}");
    }
}

fn over(under: Color, look: iced::widget::container::Style) -> Color {
    match look.background {
        Some(iced::Background::Color(c)) => {
            datadam::ui::anim::mix(under, Color { a: 1.0, ..c }, c.a)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_selection_spans_the_row() {
    let (mut window, id) = open_tree();
    let end = navigator_width(&window);
    for (node, row) in [
        (Node::Conn(id), Icon::MySql),
        (
            Node::Table(id, "orders".into(), "address".into()),
            Icon::Table,
        ),
    ] {
        let _ = window.app.update(Message::Select(node));
        let y = icon(&mut window, row).center_y() as usize;
        for theme in THEMES {
            let selected = over(theme.palette().background, style::selected_row(1.0)(&theme));
            let pixels = window.pixels(&theme, 1.0);
            for x in [8, end as usize - 9] {
                assert!(near(pixels.at(x, y), selected), "{row:?}, {theme}, {x}");
            }
        }
    }
}

#[test]
fn the_row_under_the_mouse_lights_up_also_when_the_rows_scroll() {
    let mut app = app();
    for i in 0..40 {
        add(&mut app, &format!("Shop {i}"), ConnectionMode::Normal);
    }
    let mut window = Window::new(app, SMALLEST);
    let theme = Theme::Dark;
    let lit = over(theme.palette().background, style::lit_row(&theme));
    // Left of the arrow, just above the middle of a row.
    let middle = icon(&mut window, Icon::MySql).center_y() + 5.0 * 24.0;
    let rows = |window: &mut Window| {
        let pixels = window.pixels_with_mouse(&theme);
        [-24.0, 0.0, 24.0].map(|by| near(pixels.at(8, (middle + by) as usize), lit))
    };
    assert_eq!(rows(&mut window), [false; 3]);
    window.move_to(Point::new(100.0, middle));
    assert_eq!(rows(&mut window), [false, true, false]);
    // Under a still mouse, a row further.
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -24.0 };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    assert_eq!(rows(&mut window), [false, true, false]);
    window.move_to(Point::new(600.0, middle));
    assert_eq!(rows(&mut window), [false; 3]);
}

/// Else it would stand out as a circle of its own.
#[test]
fn the_ring_has_the_colour_of_a_row_under_the_mouse() {
    let (app, id) = connected("Shop", ConnectionMode::Normal);
    let mut window = Window::new(app, SIZE);
    let icon = icon(&mut window, Icon::MySql);
    let ring = icon.position() + iced::Vector::new(18.5, 12.0);
    window.move_to(Point::new(icon.x + 60.0, icon.center_y()));
    for theme in THEMES {
        for selected in [false, true] {
            let mut row = over(theme.palette().background, style::lit_row(&theme));
            window.app.selected = selected.then_some(Node::Conn(id));
            if selected {
                row = over(row, style::selected_row(1.0)(&theme));
            }
            let seen = window.pixels_with_mouse(&theme);
            let seen = seen.at(ring.x as usize, ring.y as usize);
            let row = row.into_rgba8();
            let far = (0..3).map(|i| seen[i].abs_diff(row[i])).max().unwrap();
            assert!(far < 4, "{theme}, {selected}: {seen:?}, {row:?}");
        }
    }
}

#[test]
fn the_status_is_a_dot_on_the_icon_with_a_ring_around_it() {
    for theme in THEMES {
        for (status, dot) in [
            (
                ConnStatus::Connected(info()),
                Some(style::connected_color()),
            ),
            (ConnStatus::Connecting, Some(style::connecting_color())),
            (
                ConnStatus::Failed("no route".into()),
                Some(theme.palette().danger),
            ),
            (ConnStatus::Disconnected, None),
        ] {
            let mut app = app();
            let id = add(&mut app, "Shop", ConnectionMode::Normal);
            app.conns.entry(id).or_default().status = status;
            let mut window = Window::new(app, SIZE);
            let icon = icon(&mut window, Icon::MySql);
            for selected in [false, true] {
                let mut row = theme.palette().background;
                if selected {
                    let _ = window.app.update(Message::Select(Node::Conn(id)));
                    row = over(row, style::selected_row(1.0)(&theme));
                }
                let pixels = window.pixels(&theme, 4.0);
                let at = |x: f32, y: f32| {
                    let at = icon.position() + iced::Vector::new(x, y);
                    pixels.at((at.x * 4.0) as usize, (at.y * 4.0) as usize)
                };
                let what = format!("{theme}, {dot:?}, selected: {selected}");
                let Some(dot) = dot else {
                    let full = Icon::MySql.color(&theme);
                    let half = datadam::ui::anim::mix(row, full, 0.5);
                    let all = pixels.part(icon);
                    assert!(!all.iter().any(|p| near(*p, full)), "{what}");
                    assert!(all.iter().any(|p| near(*p, half)), "{what}");
                    continue;
                };
                // Its middle is at (18.5, 17), and it is 8 wide.
                for by in [0.0, 3.0, -3.0] {
                    assert!(near(at(18.5 + by, 17.0), dot), "{what}: {by}");
                }
                // Up and to the left the icon would be in the ring.
                for (x, y) in [(13.5, 17.0), (18.5, 12.0), (15.0, 13.5)] {
                    assert!(near(at(x, y), row), "{what}: {x}, {y}");
                }
            }
        }
    }
}

/// The first text that starts so, before scrolling.
fn text_from(window: &mut Window, start: &'static str) -> Rectangle {
    let found = window.select(move |candidate: Candidate<'_>| match candidate {
        Candidate::Text {
            content, bounds, ..
        } if content.starts_with(start) => Some(bounds),
        _ => None,
    });
    *found.first().unwrap_or_else(|| panic!("no {start}"))
}

/// Whether something floats over the things around `at` with the mouse there.
fn has_tooltip(window: &mut Window, at: Rectangle, over: Rectangle) -> bool {
    window.move_to(Point::new(600.0, 400.0));
    let without = window.pixels(&Theme::Light, 1.0).part(over);
    window.move_to(at.center());
    window.pixels(&Theme::Light, 1.0).part(over) != without
}

#[test]
fn a_long_table_name_stays_on_one_line_with_all_of_it_in_a_tooltip() {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    let long = "customer order line with the discounts of the past few years, archived";
    let tables = [
        (long, TableKind::Table),
        ("short", TableKind::Table),
        ("sales", TableKind::View),
    ];
    load_these(&mut app, id, "orders", &tables);
    let mut window = Window::new(app, SMALLEST);
    let end = navigator_width(&window);
    let name = text_from(&mut window, "cust");
    let short = text_from(&mut window, "short");
    assert!(!window.shows(long));
    assert!((name.height - short.height).abs() < 0.1, "{name:?}");
    assert!((short.y - name.y - 24.0).abs() < 0.1, "{name:?}, {short:?}");
    assert!(name.x + name.width < end, "{name:?}");
    for (at, cut) in [(name, true), (short, false)] {
        // At the right of the row, in the next pane.
        let beside = Rectangle::new(Point::new(end, at.y - 4.0), (60.0, 30.0).into());
        assert_eq!(has_tooltip(&mut window, at, beside), cut, "{at:?}");
    }
}

#[test]
fn a_long_error_is_cut_with_all_of_it_in_a_tooltip() {
    let mut app = app();
    let id = add(&mut app, "Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    let error = "no route to the server ".repeat(20);
    let failed = Response::Connected(id, Err(error.clone()));
    let _ = app.update(Message::Worker(failed));
    app.toasts.clear();
    let mut window = Window::new(app, SMALLEST);
    let shown = text_from(&mut window, "no route");
    let button = window.bounds("Try again").expect("the button");
    assert!(shown.height < 4.0 * 16.0, "{shown:?}");
    assert!(shown.y + shown.height <= button.y, "{shown:?}, {button:?}");
    let below = Rectangle {
        y: shown.y + shown.height + 40.0,
        height: 20.0,
        ..shown
    };
    assert!(has_tooltip(&mut window, shown, below));
}

/// Goes to a moment after a fold of `node` started.
fn after(window: &mut Window, node: &Node, ms: u64) {
    let at = window.app.folds[node].at + Duration::from_millis(ms);
    let _ = window.app.update(Message::Frame(at));
}

#[test]
fn a_list_that_folds_cuts_off_its_last_row() {
    let (mut window, id) = open_tree();
    window.app.motion.enabled = true;
    // Closes, as "orders" is open.
    let orders = database(id, "orders");
    let _ = window.app.update(Message::Toggle(orders.clone()));
    let _ = window.app.update(Message::Select(Node::Conn(id)));
    let list = icon(&mut window, Icon::Table).center_y() - 12.0;
    let whole = window.bounds("address").expect("the first table");
    let mut last = 72.0;
    for ms in [10, 20, 40, 60] {
        after(&mut window, &orders, ms);
        let height = window.app.folded(&orders) * 72.0;
        assert!(height < last && height > 0.0, "{ms}: {height}");
        last = height;
        // The rows keep their place and size; nothing is drawn below the list.
        assert_eq!(window.bounds("address"), Some(whole), "{ms}");
        let below = Rectangle::new(
            Point::new(30.0, (list + height).ceil() + 1.0),
            (80.0, 90.0).into(),
        );
        let pixels = window.pixels(&Theme::Light, 1.0);
        let empty = Theme::Light.palette().background;
        assert!(pixels.part(below).iter().all(|p| near(*p, empty)), "{ms}");
    }
}

#[test]
fn the_line_of_the_selected_level_is_brighter() {
    let (mut window, id) = open_tree();
    let conn = Node::Conn(id);
    let orders = database(id, "orders");
    let table = Node::Table(id, "orders".into(), "address".into());
    let y = icon(&mut window, Icon::Table).center_y() as usize;
    let icon_x = icon(&mut window, Icon::MySql).x;
    // Under the middle of the arrows.
    let lines = [icon_x - 10.0, icon_x + 2.0].map(|x| x as usize);
    for theme in THEMES {
        let look = |lit| {
            let color = style::level_line(&theme, lit);
            let under = theme.palette().background;
            datadam::ui::anim::mix(under, Color { a: 1.0, ..color }, color.a)
        };
        for (node, lit) in [
            // The parent of a closed database, and what is open itself.
            (database(id, "audit"), [true, false]),
            (conn.clone(), [true, false]),
            (orders.clone(), [false, true]),
            (table.clone(), [false, true]),
        ] {
            let _ = window.app.update(Message::Select(node.clone()));
            // Not on the row of the table, which can be selected.
            let pixels = window.pixels(&theme, 1.0);
            for (x, lit) in lines.into_iter().zip(lit) {
                let seen = pixels.at(x, y + 24);
                assert!(near(seen, look(lit)), "{theme}, {node:?}, {x}: {seen:?}");
                // One pixel wide.
                for beside in [x - 1, x + 1] {
                    let seen = pixels.at(beside, y + 24);
                    assert!(near(seen, theme.palette().background), "{seen:?}");
                }
            }
            if node == database(id, "audit") {
                continue;
            }
            // The one of the connection is also beside a closed database.
            let seen = pixels.at(lines[0], y - 48);
            assert!(near(seen, look(lit[0])), "{theme}, {node:?}: {seen:?}");
        }
    }
}
