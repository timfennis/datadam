//! What the rows of the navigator show, and where.

mod window;

use std::time::{Duration, Instant};

use datadam::app::{Action, App, ConnStatus, Load, Menu, Message, Node};
use datadam::ui::icon::Icon;
use datadam::ui::navigator::status_tip;
use datadam::ui::style;
use datadam::worker::Response;
use datadam_core::domain::{ConnId, ConnectionConfig, ConnectionMode, DriverKind};
use datadam_core::domain::{ServerInfo, TableInfo, TableKind};
use iced::keyboard::key::Named;
use iced::{Color, Event, Point, Rectangle, Theme, mouse};
use iced_test::futures::futures::StreamExt;
use iced_test::futures::futures::executor::block_on;
use iced_test::runtime::{Action as TaskAction, task};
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

fn table(i: usize) -> String {
    format!("table_{i:04}")
}

/// The connection "Shop" with a database "orders" of `count` tables, all open.
fn many_tables(count: usize, size: (f32, f32)) -> (Window, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    load_many(&mut app, id, "orders", count);
    let mut window = Window::new(app, size);
    settle(&mut window);
    (window, id)
}

fn load_many(app: &mut App, id: ConnId, database: &str, count: usize) {
    let names: Vec<_> = (0..count).map(table).collect();
    let tables: Vec<_> = names.iter().map(|n| (&**n, TableKind::Table)).collect();
    load_these(app, id, database, &tables);
}

/// The next frame. As the real window, it goes on until nothing is told anymore.
fn settle(window: &mut Window) {
    for _ in 0..3 {
        let told = window.sent.len();
        window.redraw();
        if window.sent.len() == told {
            return;
        }
    }
    panic!("it goes on: {:?}", window.sent.last());
}

fn wheel(window: &mut Window, y: f32) {
    window.move_to(Point::new(100.0, 300.0));
    // Without a frame in between.
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -y };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
}

/// Where the tree is in the window.
fn tree_area(window: &Window) -> Rectangle {
    let layout = window.app.panes.layout();
    let size = window.size;
    let regions = layout.pane_regions(3.0, 0.0, size);
    let pane = *regions.values().find(|r| r.x == 0.0).expect("a pane");
    let header = window.bounds("Database Navigator").expect("the header");
    // Half the first row above its middle.
    let top = header.y + 31.8;
    Rectangle {
        y: top,
        height: size.height - 6.0 - top,
        ..pane
    }
}

/// The middles of the names in view, checked to follow each other from the top
/// of the view to the bottom.
fn check_filled(window: &mut Window, what: &str) {
    let area = tree_area(window);
    let mut names = window.select(move |candidate: Candidate<'_>| match candidate {
        Candidate::Text {
            content,
            visible_bounds: Some(seen),
            ..
        } if seen.x < 80.0 && area.contains(seen.center()) && content != "Database Navigator" => {
            Some(seen)
        }
        _ => None,
    });
    names.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut last = area.y;
    for name in names {
        let at = name.center_y();
        assert!(at - last < 30.0, "{what}: nothing from {last} to {at}");
        last = at;
    }
    let end = area.y + area.height;
    assert!(end - last < 36.0, "{what}: nothing from {last} to {end}");
}

fn drawn(window: &Window) -> usize {
    let texts = window.texts();
    texts.iter().filter(|t| t.starts_with("table_")).count()
}

#[test]
fn only_the_rows_in_view_are_drawn() {
    let (mut window, _) = many_tables(5000, SIZE);
    for y in [0.0, 1000.0, 50_000.0, 500_000.0] {
        wheel(&mut window, y);
        let count = drawn(&window);
        assert!(count > 25 && count < 100, "{y}: {count}");
        check_filled(&mut window, &format!("{y}"));
    }
}

#[test]
fn the_wheel_reaches_the_last_table() {
    let (mut window, _) = many_tables(5000, SIZE);
    assert!(window.visible(&table(4999)).is_none());
    for _ in 0..13 {
        wheel(&mut window, 10_000.0);
        settle(&mut window);
        check_filled(&mut window, "scrolling");
    }
    let last = window.visible(&table(4999)).expect("the last table");
    let area = tree_area(&window);
    assert!(area.y + area.height - last.center_y() < 30.0, "{last:?}");
    for _ in 0..13 {
        wheel(&mut window, -10_000.0);
    }
    assert!(window.visible("Shop").is_some());
}

/// The lines of nodes that are far out of view.
#[test]
fn the_lines_are_there_after_scrolling() {
    let (mut window, _) = many_tables(5000, SIZE);
    let icon_x = icon(&mut window, Icon::MySql).x;
    wheel(&mut window, 60_000.0);
    settle(&mut window);
    let theme = Theme::Light;
    let color = style::level_line(&theme, false);
    let under = theme.palette().background;
    let line = datadam::ui::anim::mix(under, Color { a: 1.0, ..color }, color.a);
    window.move_to(Point::new(700.0, 300.0));
    let pixels = window.pixels(&theme, 1.0);
    let area = tree_area(&window);
    for x in [icon_x - 10.0, icon_x + 2.0] {
        // Below the rows that stay.
        for y in [area.y + 53.0, area.center_y(), area.y + area.height - 14.0] {
            let seen = pixels.at(x as usize, y as usize);
            assert!(near(seen, line) || x > icon_x, "{x}, {y}: {seen:?}");
            assert!(!near(seen, under), "{x}, {y}: {seen:?}");
        }
    }
}

/// The app can know an older place or size than the window has.
#[test]
fn the_panel_is_never_empty_when_the_app_is_behind() {
    let (mut window, _) = many_tables(5000, SMALLEST);
    // Before it was told anything.
    window.app.nav_view = Default::default();
    check_filled(&mut window, "at the start");
    wheel(&mut window, 60_000.0);
    settle(&mut window);
    let known = window.app.nav_view;
    for by in [-200.0, 200.0] {
        window.app.nav_view.top = known.top + by;
        check_filled(&mut window, &format!("{by} behind"));
    }
    window.app.nav_view = known;
    window.size.height = 1600.0;
    check_filled(&mut window, "a higher window");
    settle(&mut window);
    wheel(&mut window, 500_000.0);
    settle(&mut window);
    window.app.nav_view.top = 1e9;
    check_filled(&mut window, "below the end");
}

fn press(window: &mut Window, key: Named) {
    block_on(window.update(Message::NavKey { key, shift: false }));
    // The window never draws before the app heard where the view is now.
    settle(window);
}

/// Whether all of the row with this name is in view, and not behind the rows
/// that stay at the top.
fn row_in_view(window: &mut Window, label: &str) -> bool {
    let area = tree_area(window);
    let Some(name) = window.visible(label) else {
        return false;
    };
    let (top, bottom) = (name.center_y() - 12.0, name.center_y() + 12.0);
    let above = if label.starts_with("table_") {
        48.0
    } else if label.starts_with("db_") || label == "orders" {
        24.0
    } else {
        0.0
    };
    top > area.y + above - 1.0 && bottom < area.y + area.height + 1.0
}

#[test]
fn arrow_keys_keep_the_selection_in_view() {
    let (mut window, id) = many_tables(200, SMALLEST);
    let _ = window.app.update(Message::Select(database(id, "orders")));
    let down = (0..200).map(|i| (Named::ArrowDown, table(i)));
    let up = (0..199).rev().map(|i| (Named::ArrowUp, table(i)));
    let top = [(Named::ArrowUp, "orders"), (Named::ArrowUp, "Shop")];
    let top = top.map(|(key, name)| (key, name.to_string()));
    for (key, name) in down.chain(up).chain(top) {
        press(&mut window, key);
        assert!(row_in_view(&mut window, &name), "{key:?}: {name}");
    }
    // Also when the user scrolled far away from it.
    wheel(&mut window, 100_000.0);
    settle(&mut window);
    press(&mut window, Named::ArrowDown);
    assert!(row_in_view(&mut window, "orders"));
    assert!(drawn(&window) < 100);
}

/// A connection with 30 databases, of which "db_10" has 200 tables. It is
/// closed, selected, and the last one in view. The app moves.
fn database_at_the_bottom() -> (Window, Node) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    let names: Vec<_> = (0..30).map(|i| format!("db_{i:02}")).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    load_databases(&mut app, id, &names);
    load_many(&mut app, id, "db_10", 200);
    let node = database(id, "db_10");
    let _ = app.update(Message::Select(node.clone()));
    let mut window = Window::new(app, SMALLEST);
    let area = tree_area(&window);
    window.size.height -= area.height - 12.0 * 24.0;
    settle(&mut window);
    assert!(row_in_view(&mut window, "db_10"));
    assert!(!row_in_view(&mut window, "db_11"));
    window.app.motion.enabled = true;
    (window, node)
}

/// Puts off the fold of `node` that started, so it is not done before the test
/// is, on a slow computer. [`fold`] does it.
fn hold(window: &mut Window, node: &Node) {
    let fold = window.app.folds.get_mut(node).expect("it folds");
    fold.at += Duration::from_secs(60);
}

/// Frames of a fold of `node`, up to its end.
fn fold(window: &mut Window, node: &Node, from: u64) {
    for ms in (from..200).step_by(20) {
        after(window, node, ms);
        settle(window);
        check_filled(window, &format!("after {ms} ms"));
    }
    window.app.folds.remove(node);
}

#[test]
fn a_key_while_a_list_folds_open_ends_with_its_row_in_view() {
    for presses in [1, 5, 100] {
        let (mut window, node) = database_at_the_bottom();
        press(&mut window, Named::ArrowRight);
        hold(&mut window, &node);
        after(&mut window, &node, 10);
        settle(&mut window);
        for _ in 0..presses {
            press(&mut window, Named::ArrowDown);
        }
        fold(&mut window, &node, 20);
        let name = table(presses - 1);
        assert!(row_in_view(&mut window, &name), "{presses}");
        // And back, over all of it.
        for _ in 0..presses {
            press(&mut window, Named::ArrowUp);
        }
        assert!(row_in_view(&mut window, "db_10"), "{presses}");
    }
}

#[test]
fn a_key_while_a_list_folds_closed_ends_with_its_row_in_view() {
    let (mut window, node) = database_at_the_bottom();
    press(&mut window, Named::ArrowRight);
    fold(&mut window, &node, 0);
    // To the last database, below the tables, and back to the open one.
    for _ in 0..219 {
        press(&mut window, Named::ArrowDown);
    }
    assert!(row_in_view(&mut window, "db_29"));
    let _ = window.app.update(Message::Toggle(node.clone()));
    hold(&mut window, &node);
    after(&mut window, &node, 10);
    settle(&mut window);
    for _ in 0..12 {
        press(&mut window, Named::ArrowDown);
    }
    fold(&mut window, &node, 20);
    assert_eq!(window.app.selected, Some(sibling(&node, "db_22")));
    assert!(row_in_view(&mut window, "db_22"));
}

fn sibling(node: &Node, name: &str) -> Node {
    match node {
        Node::Db(id, _) => database(*id, name),
        other => panic!("{other:?}"),
    }
}

/// iced remembers how far a longer tree was scrolled, and would go back there.
#[test]
fn a_database_that_opens_again_with_a_key_stays_in_view() {
    let (mut window, node) = database_at_the_bottom();
    // It is in view when the closed tree is scrolled to its end.
    let node = sibling(&node, "db_25");
    let Node::Db(id, name) = node.clone() else {
        unreachable!();
    };
    load_many(&mut window.app, id, &name, 200);
    let toggle = |window: &mut Window| {
        let _ = window.app.update(Message::Toggle(node.clone()));
        fold(window, &node, 0);
    };
    toggle(&mut window);
    wheel(&mut window, 100_000.0);
    settle(&mut window);
    toggle(&mut window);
    assert!(row_in_view(&mut window, "db_25"));
    press(&mut window, Named::ArrowRight);
    fold(&mut window, &node, 0);
    assert!(row_in_view(&mut window, "db_25"));
}

#[test]
fn a_user_who_scrolls_away_during_a_fold_stays_there() {
    let (mut window, node) = database_at_the_bottom();
    press(&mut window, Named::ArrowRight);
    hold(&mut window, &node);
    after(&mut window, &node, 10);
    settle(&mut window);
    press(&mut window, Named::ArrowDown);
    settle(&mut window);
    wheel(&mut window, -1000.0);
    settle(&mut window);
    fold(&mut window, &node, 20);
    assert_eq!(window.app.nav_view.top, 0.0);
    assert!(row_in_view(&mut window, "Shop"));
}

/// The message about a scroll by the app comes later than its scroll.
#[test]
fn a_user_who_scrolls_right_after_a_key_stays_there() {
    let (mut window, id) = many_tables(5000, SIZE);
    let selected = Node::Table(id, "orders".into(), table(2000));
    let _ = window.app.update(Message::Select(selected));
    // As if nothing was told yet.
    window.app.nav_view = Default::default();
    let key = Message::NavKey {
        key: Named::ArrowDown,
        shift: false,
    };
    let mut actions = task::into_stream(window.app.update(key)).expect("a scroll");
    while let Some(action) = block_on(actions.next()) {
        match action {
            TaskAction::Widget(operation) => {
                window.operate(operation);
                wheel(&mut window, 60_000.0);
                settle(&mut window);
            }
            TaskAction::Output(late) => {
                let more = window.app.update(late);
                block_on(window.finish(more));
            }
            _ => {}
        }
    }
    settle(&mut window);
    check_filled(&mut window, "after the late message");
    let moved = 2001.0 * 24.0;
    let top = window.app.nav_view.top;
    assert!(top > moved + 50_000.0, "{top}");
}

/// [`database_at_the_bottom`] with the one above it, or more, opening: their
/// tables are not there yet.
fn loading_above(names: &[&str]) -> (Window, Node) {
    let (mut window, node) = database_at_the_bottom();
    for name in names {
        let above = sibling(&node, name);
        let Node::Db(id, _) = above else {
            unreachable!();
        };
        let state = window.app.conns.get_mut(&id).expect("the connection");
        state.tables.insert(name.to_string(), Load::Loading);
        let _ = window.app.update(Message::Toggle(above.clone()));
        fold(&mut window, &above, 0);
    }
    let _ = window.app.update(Message::Select(sibling(&node, names[0])));
    while window.app.selected.as_ref() != Some(&node) {
        press(&mut window, Named::ArrowDown);
    }
    assert!(row_in_view(&mut window, "db_10"));
    (window, node)
}

fn many(count: usize) -> Vec<TableInfo> {
    let info = |i| TableInfo {
        name: table(i),
        kind: TableKind::Table,
        engine: None,
        rows_estimate: None,
        comment: String::new(),
    };
    (0..count).map(info).collect()
}

fn tables_of(node: &Node, tables: Result<Vec<TableInfo>, String>) -> Message {
    match node {
        Node::Db(id, name) => Message::Worker(Response::Tables(*id, name.clone(), tables)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn tables_that_arrive_above_the_selection_leave_it_in_view() {
    for count in [1, 5, 200] {
        let (mut window, node) = loading_above(&["db_09"]);
        let above = sibling(&node, "db_09");
        block_on(window.update(tables_of(&above, Ok(many(count)))));
        settle(&mut window);
        if count > 1 {
            fold(&mut window, &above, 0);
        }
        assert!(row_in_view(&mut window, "db_10"), "{count}");
    }
    // Without animations, and with an error of more than one row.
    let error = Err("no route to the server ".repeat(20));
    for tables in [Ok(many(200)), error] {
        let (mut window, node) = loading_above(&["db_09"]);
        window.app.motion.enabled = false;
        block_on(window.update(tables_of(&sibling(&node, "db_09"), tables)));
        settle(&mut window);
        assert!(row_in_view(&mut window, "db_10"));
    }
}

/// iced says nothing about the view as long as everything fits.
#[test]
fn an_error_that_makes_the_tree_too_high_leaves_the_selection_in_view() {
    let (mut window, node) = loading_above(&["db_09"]);
    let Node::Db(id, _) = &node else {
        unreachable!();
    };
    let names = (0..11).map(|i| format!("db_{i:02}")).collect();
    let state = window.app.conns.get_mut(id).expect("the connection");
    state.databases = Load::Ready(names);
    window.size.height += 40.0;
    window.app.motion.enabled = false;
    // As if this was the first frame.
    let mut window = Window::new(window.app, (window.size.width, window.size.height));
    window.app.nav_view = Default::default();
    settle(&mut window);
    assert_eq!(window.app.nav_view, Default::default());
    let error = Err("no route to the server ".repeat(20));
    block_on(window.update(tables_of(&sibling(&node, "db_09"), error)));
    settle(&mut window);
    assert!(window.app.nav_view.top > 0.0);
    assert!(row_in_view(&mut window, "db_10"));
}

/// The second comes when the scroll for the first did not even start.
#[test]
fn two_lists_that_arrive_at_once_leave_the_selection_in_view() {
    let (mut window, node) = loading_above(&["db_05", "db_08"]);
    let lists = ["db_05", "db_08"].map(|name| sibling(&node, name));
    let tasks = lists
        .each_ref()
        .map(|above| window.app.update(tables_of(above, Ok(many(100)))));
    for task in tasks {
        block_on(window.finish(task));
    }
    settle(&mut window);
    fold(&mut window, &lists[0], 0);
    fold(&mut window, &lists[1], 0);
    assert!(row_in_view(&mut window, "db_10"));
}

#[test]
fn tables_that_arrive_leave_the_view_alone_when_the_user_scrolled_away() {
    let (mut window, node) = loading_above(&["db_09"]);
    wheel(&mut window, 100_000.0);
    settle(&mut window);
    assert!(window.visible("db_10").is_none());
    let top = window.app.nav_view.top;
    let above = sibling(&node, "db_09");
    block_on(window.update(tables_of(&above, Ok(many(200)))));
    settle(&mut window);
    fold(&mut window, &above, 0);
    assert_eq!(window.app.nav_view.top, top);
}

#[test]
fn databases_that_arrive_above_the_selection_leave_it_in_view() {
    for away in [false, true] {
        let mut app = app();
        let first = add(&mut app, "Shop", ConnectionMode::Normal);
        let others: Vec<_> = (0..40)
            .map(|i| add(&mut app, &format!("Other {i:02}"), ConnectionMode::Normal))
            .collect();
        let state = app.conns.entry(first).or_default();
        state.status = ConnStatus::Connected(info());
        state.databases = Load::Loading;
        app.expanded.insert(Node::Conn(first));
        let _ = app.update(Message::Select(Node::Conn(others[4])));
        app.motion.enabled = true;
        let mut window = Window::new(app, SMALLEST);
        settle(&mut window);
        press(&mut window, Named::ArrowDown);
        if away {
            wheel(&mut window, 100_000.0);
            settle(&mut window);
        }
        assert_eq!(row_in_view(&mut window, "Other 05"), !away);
        let top = window.app.nav_view.top;
        let names = (0..60).map(|i| format!("db_{i:02}")).collect();
        let loaded = Response::Databases(first, Ok(names));
        block_on(window.update(Message::Worker(loaded)));
        settle(&mut window);
        fold(&mut window, &Node::Conn(first), 0);
        if away {
            assert_eq!(window.app.nav_view.top, top);
        } else {
            assert!(row_in_view(&mut window, "Other 05"));
        }
    }
}

/// An error above it is higher than a row, and nobody told the app how wide
/// the navigator is as long as everything fits.
#[test]
fn a_row_below_a_long_error_is_revealed_before_the_app_knows_the_width() {
    let mut app = app();
    let failed = add(&mut app, "Broken", ConnectionMode::Normal);
    let error = "no route to the server ".repeat(20);
    app.conns.entry(failed).or_default().status = ConnStatus::Failed(error);
    app.expanded.insert(Node::Conn(failed));
    let id = add(&mut app, "Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Worker(Response::Connected(id, Ok(info()))));
    app.toasts.clear();
    load_databases(&mut app, id, &["orders"]);
    load_many(&mut app, id, "orders", 200);
    let _ = app.update(Message::Select(Node::Conn(id)));
    let mut window = Window::new(app, SMALLEST);
    settle(&mut window);
    assert_eq!(window.app.nav_view, Default::default());
    for key in [Named::ArrowRight, Named::ArrowDown, Named::ArrowRight] {
        press(&mut window, key);
    }
    for _ in 0..100 {
        let _ = window.app.update(Message::NavKey {
            key: Named::ArrowDown,
            shift: false,
        });
    }
    // Only the last one is done, as if there was no time for the others.
    window.app.nav_view = Default::default();
    press(&mut window, Named::ArrowDown);
    assert!(row_in_view(&mut window, &table(100)));
}

#[test]
fn a_shorter_list_never_leaves_the_panel_empty() {
    let (mut window, id) = many_tables(5000, SIZE);
    wheel(&mut window, 500_000.0);
    settle(&mut window);
    assert!(window.app.nav_view.top > 100_000.0);
    // At once, before the next frame.
    let _ = window.app.update(Message::Do(Action::RefreshDatabases(id)));
    assert!(row_in_view(&mut window, "Shop"));
    assert!(row_in_view(&mut window, "Loading databases…"));
    settle(&mut window);
    load_databases(&mut window.app, id, &["orders"]);
    load_many(&mut window.app, id, "orders", 5000);
    check_filled(&mut window, "loaded again");
    settle(&mut window);
    wheel(&mut window, 500_000.0);
    settle(&mut window);
    check_filled(&mut window, "at the end again");
    let _ = window.app.update(Message::Do(Action::Disconnect(id)));
    assert!(row_in_view(&mut window, "Shop"));
}

/// Another row can be at the same place among those that are drawn, for a double
/// click too.
#[test]
fn rows_work_as_always_after_scrolling() {
    let (mut window, id) = many_tables(5000, SIZE);
    wheel(&mut window, 60_000.0);
    settle(&mut window);
    let name = table(2510);
    let at = window.visible(&name).expect("the table").center();
    window.click_at(at);
    let node = Node::Table(id, "orders".into(), name.clone());
    assert_eq!(window.app.selected, Some(node));
    // The app hears of the place of the view between the clicks.
    window.app.nav_view.top -= 100.0;
    window.redraw();
    window.click_at(at);
    let opened = window.sent.iter().filter_map(|m| match m {
        Message::Do(Action::OpenData { table, .. }) => Some(table.clone()),
        _ => None,
    });
    assert_eq!(opened.collect::<Vec<_>>(), [name]);
    // A click on another row is not the second one of a double click.
    window.sent.clear();
    window.click_at(at);
    wheel(&mut window, 24.0);
    settle(&mut window);
    window.click_at(at);
    let opens = |m: &Message| matches!(m, Message::Do(Action::OpenData { .. }));
    assert!(!window.sent[1..].iter().any(opens));

    window.send(vec![
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
    let menu = window.app.menu.as_ref().map(|m| m.menu.clone());
    assert_eq!(menu, Some(Menu::Table(id, "orders".into(), table(2511))));
}

#[test]
fn a_tooltip_goes_with_its_row() {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    let mut names: Vec<_> = (0..500).map(table).collect();
    names[250] = "a table with a name that is far too long for the navigator, really".into();
    let tables: Vec<_> = names.iter().map(|n| (&**n, TableKind::Table)).collect();
    load_these(&mut app, id, "orders", &tables);
    let mut window = Window::new(app, SMALLEST);
    settle(&mut window);
    wheel(&mut window, 242.0 * 24.0);
    settle(&mut window);
    let next = window.visible(&table(251)).expect("the one below it");
    let at = Rectangle {
        y: next.y - 24.0,
        ..next
    };
    let beside = Rectangle::new(
        Point::new(navigator_width(&window), at.y - 4.0),
        (60.0, 30.0).into(),
    );
    assert!(has_tooltip(&mut window, at, beside));
    // The mouse stays, and another row comes under it.
    let with = window.pixels(&Theme::Light, 1.0).part(beside);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -480.0 };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    settle(&mut window);
    assert!(window.pixels(&Theme::Light, 1.0).part(beside) != with);
    assert!(!has_tooltip(&mut window, at, beside));
}

/// The right edge of the tree.
fn tree_end(window: &Window) -> f32 {
    navigator_width(window) - 6.0
}

/// Where the scrollbar starts and ends below the top of the tree, and its
/// colour, in the frame at `now`.
fn bar_at(window: &mut Window, theme: &Theme, now: Instant) -> Option<(f32, f32, [u8; 3])> {
    // A selected row would be behind it.
    let selected = window.app.selected.take();
    let area = tree_area(window);
    let pixels = window.pixels_at(theme, 1.0, now);
    window.app.selected = selected;
    let end = tree_end(window) as usize;
    let column = |x: usize| {
        let rows = area.y as usize..(area.y + area.height) as usize;
        rows.map(|y| pixels.at(x, y)).collect::<Vec<_>>()
    };
    let background = theme.palette().background;
    for beside in [end - 6, end] {
        assert!(
            column(beside).iter().all(|p| near(*p, background)),
            "5 px wide"
        );
    }
    let middle = column(end - 3);
    let empty = background.into_rgba8();
    let drawn = |p: &[u8; 3]| p[..] != empty[..3];
    let first = middle.iter().position(drawn)?;
    let last = middle.iter().rposition(drawn)?;
    Some((first as f32, last as f32 + 1.0, middle[(first + last) / 2]))
}

fn bar(window: &mut Window, theme: &Theme) -> Option<(f32, f32)> {
    bar_at(window, theme, Instant::now()).map(|(start, end, _)| (start, end))
}

const AWAY: Point = Point::new(700.0, 300.0);

#[test]
fn the_scrollbar_comes_with_the_mouse_and_goes_without() {
    for theme in THEMES {
        let (mut window, _) = many_tables(200, SIZE);
        window.move_to(AWAY);
        assert_eq!(bar(&mut window, &theme), None);
        window.move_to(Point::new(100.0, 300.0));
        let (start, end) = bar(&mut window, &theme).expect("a scrollbar");
        assert!(start < 2.0 && end - start > 20.0, "{start}, {end}");
        window.move_to(AWAY);
        assert_eq!(bar(&mut window, &theme), None);

        // With animations it fades.
        let (mut window, _) = many_tables(200, SIZE);
        window.app.motion.enabled = true;
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        window.move_to(Point::new(100.0, 300.0));
        assert_eq!(bar_at(&mut window, &theme, now), None);
        let (.., half) = bar_at(&mut window, &theme, after(80)).expect("it comes");
        let (.., full) = bar_at(&mut window, &theme, after(400)).expect("it is there");
        assert_ne!(half, full);
        window.move_to(AWAY);
        assert!(bar_at(&mut window, &theme, after(500)).is_some());
        assert_eq!(bar_at(&mut window, &theme, after(800)), None);
    }
}

#[test]
fn it_shows_while_scrolling() {
    let (mut window, id) = many_tables(200, SIZE);
    window.move_to(AWAY);
    let selected = Node::Table(id, "orders".into(), table(150));
    let _ = window.app.update(Message::Select(selected));
    let theme = Theme::Dark;
    assert_eq!(bar(&mut window, &theme), None);
    press(&mut window, Named::ArrowDown);
    let now = Instant::now();
    let (start, ..) = bar_at(&mut window, &theme, now).expect("a scrollbar");
    assert!(start > 200.0, "{start}");
    let later = now + Duration::from_millis(1100);
    assert_eq!(bar_at(&mut window, &theme, later), None);
}

fn mouse_button(window: &mut Window, event: fn(mouse::Button) -> mouse::Event) {
    window.send(vec![Event::Mouse(event(mouse::Button::Left))]);
}

#[test]
fn it_can_be_dragged() {
    let (mut window, _) = many_tables(200, SIZE);
    let theme = Theme::Light;
    let area = tree_area(&window);
    let x = tree_end(&window) - 3.0;
    let selected = window.app.selected.clone();
    // A pixel beside the bar is good enough.
    window.move_to(Point::new(x + 4.0, area.y + 10.0));
    let (start, end) = bar(&mut window, &theme).expect("a scrollbar");
    mouse_button(&mut window, mouse::Event::ButtonPressed);
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, 0.0);
    // Also when the mouse is not on it anymore.
    window.move_to(Point::new(x + 200.0, area.y + 110.0));
    settle(&mut window);
    let (moved, moved_end) = bar(&mut window, &theme).expect("a scrollbar");
    assert!((moved - start - 100.0).abs() < 2.0, "{moved}");
    assert!((moved_end - moved - end + start).abs() < 2.0);
    let all = 202.0 * 24.0 + 10.0;
    let top = window.app.nav_view.top;
    assert!((top - 100.0 * all / area.height).abs() < 60.0, "{top}");
    window.move_to(Point::new(x, 2000.0));
    settle(&mut window);
    assert!(row_in_view(&mut window, &table(199)));
    window.move_to(Point::new(x, area.y + 200.0));
    mouse_button(&mut window, mouse::Event::ButtonReleased);
    settle(&mut window);
    let top = window.app.nav_view.top;
    window.move_to(Point::new(x, area.y + 100.0));
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, top);
    // Beside the thumb, its middle comes to the mouse.
    window.click_at(Point::new(x, area.y + 400.0));
    settle(&mut window);
    let (start, end) = bar(&mut window, &theme).expect("a scrollbar");
    assert!(((start + end) / 2.0 - 400.0).abs() < 2.0, "{start}, {end}");
    // No row noticed.
    assert_eq!(window.app.selected, selected);
}

#[test]
fn a_tree_that_fits_has_none() {
    let (mut window, id) = open_tree();
    let address = icon(&mut window, Icon::Table).center_y();
    let at = Point::new(tree_end(&window) - 3.0, address);
    window.move_to(at);
    for theme in THEMES {
        assert_eq!(bar(&mut window, &theme), None);
    }
    // All of a row works then.
    window.click_at(at);
    let node = Node::Table(id, "orders".into(), "address".into());
    assert_eq!(window.app.selected, Some(node));
}

#[test]
fn the_rows_do_not_move_when_the_scrollbar_comes() {
    let (mut window, _) = many_tables(200, SIZE);
    let theme = Theme::Dark;
    let area = tree_area(&window);
    let rows = Rectangle {
        width: tree_end(&window) - 5.0,
        ..area
    };
    window.move_to(AWAY);
    let without = window.pixels(&theme, 1.0).part(rows);
    window.move_to(Point::new(tree_end(&window) - 3.0, 300.0));
    assert!(bar(&mut window, &theme).is_some());
    assert!(window.pixels(&theme, 1.0).part(rows) == without);
}

#[test]
fn the_scrollbar_leaves_the_count_and_the_mark_alone() {
    let (mut app, id) = connected("Shop", ConnectionMode::ReadOnly);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    load_many(&mut app, id, "orders", 200);
    let mut window = Window::new(app, SIZE);
    settle(&mut window);
    let end = tree_end(&window);
    let count = window.bounds("200").expect("the count");
    let mark = icon(&mut window, Icon::Lock);
    for (at, node) in [(count, database(id, "orders")), (mark, Node::Conn(id))] {
        let right = at.x + at.width;
        // As far from the end as in the design, clear of the bar.
        assert!((end - right - 6.0).abs() < 1.0, "{right}, {end}");
        window.click_at(Point::new(right - 0.5, at.center_y()));
        assert!(!window.app.is_open(&node), "{node:?}");
        window.click_at(Point::new(right - 0.5, at.center_y()));
        assert!(window.app.is_open(&node), "{node:?}");
        settle(&mut window);
    }
}

/// The look of the two rows at the top, without the scrollbar.
fn top_rows(window: &mut Window, theme: &Theme) -> Vec<[u8; 3]> {
    let area = tree_area(window);
    let rows = Rectangle {
        y: area.y + 1.0,
        width: tree_end(window) - 7.0,
        height: 46.0,
        ..area
    };
    window.pixels_with_mouse(theme).part(rows)
}

#[test]
fn the_rows_that_stay_look_as_at_their_own_place() {
    let (mut window, id) = many_tables(200, SIZE);
    let area = tree_area(&window);
    for theme in THEMES {
        for selected in [
            Node::Conn(id),
            database(id, "orders"),
            Node::Table(id, "orders".into(), table(190)),
        ] {
            let _ = window.app.update(Message::Select(selected.clone()));
            for mouse in [
                AWAY,
                Point::new(100.0, area.y + 12.0),
                Point::new(100.0, area.y + 36.0),
            ] {
                let mut looks = [0.0, 1.0, 12.0, 1007.0].map(|y| {
                    wheel(&mut window, -100_000.0);
                    wheel(&mut window, y);
                    window.move_to(mouse);
                    settle(&mut window);
                    top_rows(&mut window, &theme)
                });
                let own = std::mem::take(&mut looks[0]);
                for (look, y) in looks[1..].iter().zip([1, 12, 1007]) {
                    assert!(*look == own, "{theme}, {selected:?}, {mouse:?}, {y}");
                }
            }
        }
    }
}

#[test]
fn a_row_that_stays_takes_the_mouse() {
    let (mut window, id) = many_tables(200, SIZE);
    wheel(&mut window, 1007.0);
    settle(&mut window);
    let orders = window.visible("orders").expect("it stays");
    // The wheel scrolls the tree under it.
    window.move_to(orders.center());
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -100.0 };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, 1107.0);
    assert_eq!(window.visible("orders"), Some(orders));

    window.sent.clear();
    window.send(vec![
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
    let menus = window.sent.iter().filter_map(|m| match m {
        Message::ShowMenu(menu) => Some(menu.clone()),
        _ => None,
    });
    let menu = Menu::Db(id, "orders".into());
    assert_eq!(menus.collect::<Vec<_>>(), [menu]);
    window.app.menu = None;

    // Its icon has a tooltip, and a double click is two clicks.
    let shop = icon(&mut window, Icon::MySql);
    let below = Rectangle {
        y: shop.y + 30.0,
        width: 60.0,
        height: 20.0,
        ..shop
    };
    assert!(has_tooltip(&mut window, shop, below));
    window.sent.clear();
    window.click_at(orders.center());
    window.click_at(orders.center());
    let clicks = window.sent.iter().filter_map(|m| match m {
        Message::Toggle(node) | Message::Select(node) => Some(node.clone()),
        Message::Do(what) => panic!("{what:?}"),
        _ => None,
    });
    let node = database(id, "orders");
    assert_eq!(clicks.collect::<Vec<_>>(), [node.clone(), node]);
}

#[test]
fn a_row_behind_one_that_stays_does_not_notice_the_mouse() {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    let mut names: Vec<_> = (0..200).map(table).collect();
    names[50] = "a table with a name that is far too long for the navigator, really".into();
    let tables: Vec<_> = names.iter().map(|n| (&**n, TableKind::Table)).collect();
    load_these(&mut app, id, "orders", &tables);
    let mut window = Window::new(app, SMALLEST);
    settle(&mut window);
    // First below the rows that stay, where it has a tooltip, then behind them.
    for (rows, shows) in [(50.0, true), (51.0, false)] {
        wheel(&mut window, -10_000.0);
        wheel(&mut window, rows * 24.0);
        settle(&mut window);
        let y = tree_area(&window).y + if shows { 48.0 } else { 24.0 };
        let row = Rectangle::new(Point::new(60.0, y), (40.0, 24.0).into());
        let beside = Rectangle::new(Point::new(navigator_width(&window), y), (60.0, 30.0).into());
        assert_eq!(has_tooltip(&mut window, row, beside), shows, "{rows}");
    }
}

/// The connection "Shop" with a database "orders" of 20 tables, all open, and
/// 60 more connections.
fn before_more_connections() -> (Window, ConnId) {
    let (mut window, id) = many_tables(20, SIZE);
    for i in 0..60 {
        let name = format!("Other {i:02}");
        add(&mut window.app, &name, ConnectionMode::Normal);
    }
    settle(&mut window);
    (window, id)
}

#[test]
fn a_row_that_is_pushed_out_only_takes_the_mouse_where_it_shows() {
    // Where the next connection is, and where the click.
    for (next, y, name) in [
        (40.0, -5.0, None),
        (40.0, 5.0, Some("Shop")),
        (40.0, 23.0, Some("Shop")),
        (40.0, 30.0, Some("orders")),
        (60.0, 30.0, Some("orders")),
        (60.0, 50.0, Some("table_0019")),
        (14.0, -5.0, None),
        (14.0, 5.0, Some("Shop")),
        (14.0, 20.0, Some("Other 00")),
    ] {
        let (mut window, id) = before_more_connections();
        let area = tree_area(&window);
        wheel(&mut window, 22.0 * 24.0 - next);
        settle(&mut window);
        window.sent.clear();
        window.click_at(Point::new(100.0, area.y + y));
        let clicked = window.sent.iter().find_map(|m| match m {
            Message::Toggle(node) | Message::Select(node) => Some(node.clone()),
            _ => None,
        });
        let node = name.map(|name| match name {
            "Shop" => Node::Conn(id),
            "orders" => database(id, "orders"),
            "Other 00" => Node::Conn(window.app.config.connections[1].id),
            table => Node::Table(id, "orders".into(), table.into()),
        });
        assert_eq!(clicked, node, "{next}, {y}");
    }
}

/// 30 databases, of which "db_10" is open and scrolled through.
fn inside_a_database(animate: bool) -> (Window, Node) {
    let (mut window, node) = database_at_the_bottom();
    window.app.motion.enabled = false;
    let _ = window.app.update(Message::Toggle(node.clone()));
    settle(&mut window);
    wheel(&mut window, 2007.0);
    settle(&mut window);
    window.move_to(AWAY);
    window.app.motion.enabled = animate;
    (window, node)
}

/// Clicks the row with this name, and goes through the fold of `node`. The row
/// stays where it is, and nothing is empty.
fn click_and_fold(window: &mut Window, name: &str, node: &Node) {
    let at = window.visible(name).expect("the row");
    window.click_at(at.center());
    window.move_to(AWAY);
    let animated = window.app.motion.enabled;
    if animated {
        hold(window, node);
    }
    for ms in (0..200).step_by(10) {
        if animated {
            after(window, node, ms);
        }
        settle(window);
        let now = window.visible_all(name);
        // The row at its own place can be higher, behind those that stay.
        let now = now.last().expect("the row");
        assert!((now.y - at.y).abs() < 0.6, "{ms}: {at:?}, {now:?}");
        if name != "Shop" {
            check_filled(window, &format!("{ms}"));
        }
    }
    window.app.folds.remove(node);
}

#[test]
fn a_row_that_stays_folds_its_list_on_a_click() {
    for animate in [false, true] {
        for name in ["db_10", "Shop"] {
            let (mut window, database) = inside_a_database(animate);
            let Node::Db(id, _) = &database else {
                unreachable!();
            };
            let node = match name {
                "Shop" => Node::Conn(*id),
                _ => database.clone(),
            };
            click_and_fold(&mut window, name, &node);
            assert!(!window.app.is_open(&node));
            assert!(row_in_view(&mut window, name), "{animate}, {name}");
            // At its own place, and not twice.
            assert_eq!(window.visible_all(name).len(), 1, "{animate}, {name}");
            // And open again, from there.
            click_and_fold(&mut window, name, &node);
            assert!(window.app.is_open(&node));
            assert_eq!(window.visible_all(name).len(), 1, "{animate}, {name}");
            let below = match name {
                "Shop" => "db_00",
                _ => "table_0000",
            };
            let row = window.visible(name).expect("the row");
            let below = window.visible(below).expect("the first one below it");
            let by = below.center_y() - row.center_y();
            assert!((by - 24.0).abs() < 0.1, "{animate}, {name}: {by}");
        }
    }
}

/// The rows below it come up to it; those above the end stay where they are.
#[test]
fn the_list_of_a_row_that_stays_goes_without_a_jump() {
    let (mut window, node) = inside_a_database(true);
    let area = tree_area(&window);
    let at = window.visible("db_10").expect("it stays").center();
    window.click_at(at);
    window.move_to(AWAY);
    hold(&mut window, &node);
    let mut last = f32::INFINITY;
    let shop = |window: &mut Window| {
        let row = Rectangle {
            height: 23.0,
            width: tree_end(window) - 7.0,
            ..area
        };
        window.pixels(&Theme::Dark, 1.0).part(row)
    };
    // Its dot is done with the ring of a new connection by then.
    after(&mut window, &node, 0);
    let connection = shop(&mut window);
    for ms in (0..200).step_by(5) {
        after(&mut window, &node, ms);
        settle(&mut window);
        // Nothing shows through or beside the rows that stay.
        assert!(shop(&mut window) == connection, "{ms}");
        let top = window.app.nav_view.top;
        let shown = window.app.folded(&node) * 200.0 * 24.0;
        let own = 11.0 * 24.0;
        let end = own + 24.0 + shown;
        let expected = 2007.0_f32.min(end - 48.0);
        assert!((top - expected).abs() < 1.0, "{ms}: {top}, {expected}");
        if let Some(next) = window.visible("db_11") {
            // Up only, and then it stays.
            assert!(next.y < last + 0.01, "{ms}: {next:?}, {last}");
            assert!(next.center_y() > area.y + 48.0, "{ms}: {next:?}");
            last = next.y;
        }
    }
    assert!(last < f32::INFINITY);
}

#[test]
fn a_second_click_halfway_opens_it_from_there() {
    let (mut window, node) = inside_a_database(true);
    let at = window.visible("db_10").expect("it stays").center();
    window.click_at(at);
    hold(&mut window, &node);
    after(&mut window, &node, 80);
    settle(&mut window);
    let top = window.app.nav_view.top;
    assert!(top < 2000.0 && top > 11.0 * 24.0, "{top}");
    let _ = window.app.update(Message::Toggle(node.clone()));
    hold(&mut window, &node);
    for ms in (0..200).step_by(20) {
        after(&mut window, &node, ms);
        settle(&mut window);
        assert!((window.app.nav_view.top - top).abs() < 1.0, "{ms}");
    }
}

/// iced keeps an offset beyond the end of a shorter tree, and goes back to it.
#[test]
fn a_list_closed_far_down_opens_again_without_a_jump() {
    for animate in [false, true] {
        let (mut window, node) = database_at_the_bottom();
        window.app.motion.enabled = false;
        let last = sibling(&node, "db_28");
        let Node::Db(id, name) = last.clone() else {
            unreachable!();
        };
        load_many(&mut window.app, id, &name, 200);
        let _ = window.app.update(Message::Toggle(last.clone()));
        settle(&mut window);
        // Its row is in the middle of the view.
        wheel(&mut window, 25.0 * 24.0);
        settle(&mut window);
        window.app.motion.enabled = animate;
        let places = [false, true].map(|open| {
            let at = window.visible("db_28").expect("the row").center();
            window.click_at(at);
            window.move_to(AWAY);
            if animate {
                hold(&mut window, &last);
                fold(&mut window, &last, 0);
            }
            settle(&mut window);
            assert_eq!(window.app.is_open(&last), open);
            assert!(row_in_view(&mut window, "db_28"), "{animate}");
            window.visible("db_28")
        });
        // The tree got too short for the view, but it stays there after that.
        assert_eq!(places[0], places[1], "{animate}");
    }
}

/// Settling is over when the list is closed.
#[test]
fn the_user_can_scroll_on_after_a_click_on_a_row_that_stays() {
    for animate in [false, true] {
        let (mut window, node) = inside_a_database(animate);
        click_and_fold(&mut window, "db_10", &node);
        wheel(&mut window, 100.0);
        settle(&mut window);
        assert_eq!(window.app.nav_view.top, 340.0, "{animate}");
        settle(&mut window);
        assert_eq!(window.app.nav_view.top, 340.0, "{animate}");
    }
}

#[test]
fn disconnecting_from_a_row_that_stays_leaves_it_in_view() {
    let (mut window, node) = inside_a_database(false);
    let Node::Db(id, _) = node else {
        unreachable!();
    };
    for i in 0..40 {
        add(
            &mut window.app,
            &format!("Other {i}"),
            ConnectionMode::Normal,
        );
    }
    settle(&mut window);
    let _ = window.app.update(Message::Do(Action::Disconnect(id)));
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, 0.0);
    assert!(row_in_view(&mut window, "Shop"));
}

#[test]
fn the_selection_is_never_behind_the_rows_that_stay() {
    let (mut window, id) = many_tables(200, SMALLEST);
    let last = Node::Table(id, "orders".into(), table(199));
    let _ = window.app.update(Message::Select(last));
    for i in (0..199).rev() {
        press(&mut window, Named::ArrowUp);
        let area = tree_area(&window);
        let name = window.visible(&table(i)).expect("the selected table");
        assert!(name.center_y() - 12.0 > area.y + 47.0, "{i}: {name:?}");
        // So a click there is on it.
        window.sent.clear();
        window.click_at(name.center());
        let node = Node::Table(id, "orders".into(), table(i));
        let on_it = |m: &Message| matches!(m, Message::Select(n) if *n == node);
        assert!(window.sent.iter().any(on_it), "{i}");
        // Or the next one would be the second of a double click.
        window.move_to(AWAY);
    }
}
