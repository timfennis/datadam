//! Trees to test the navigator with, and what is where in them.

// Each test file uses its own part of this.
#![allow(dead_code)]

use std::time::Duration;

use crate::window::Window;
use datadam::app::{App, Load, Message, Node};
use datadam::ui::icon::Icon;
use datadam::worker::Response;
use datadam_core::domain::{ConnId, ConnectionConfig, ConnectionMode, DriverKind};
use datadam_core::domain::{ServerInfo, TableInfo, TableKind};
use iced::keyboard::key::Named;
use iced::{Color, Event, Point, Rectangle, Theme, mouse};
use iced_test::futures::futures::executor::block_on;
use iced_test::selector::Candidate;

pub const SIZE: (f32, f32) = (1280.0, 800.0);

/// The smallest window `main.rs` allows.
pub const SMALLEST: (f32, f32) = (800.0, 500.0);

pub const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

pub fn app() -> App {
    let mut app = App::new(datadam_core::testing::ports());
    app.motion.enabled = false;
    app
}

pub fn add(app: &mut App, name: &str, mode: ConnectionMode) -> ConnId {
    let mut connection = ConnectionConfig::new(DriverKind::MySql);
    connection.name = name.into();
    connection.password = "secret".into();
    connection.mode = mode;
    let id = connection.id;
    app.config.upsert(connection);
    id
}

pub fn info() -> ServerInfo {
    ServerInfo {
        version: "8.0.42-0ubuntu0.22.04.1".into(),
        flavor: DriverKind::MySql,
    }
}

/// An app with one connection, which is not open in the tree.
pub fn connected(name: &str, mode: ConnectionMode) -> (App, ConnId) {
    let mut app = app();
    let id = add(&mut app, name, mode);
    let _ = app.update(Message::Worker(Response::Connected(id, Ok(info()))));
    // It would lie over other things.
    app.toasts.clear();
    (app, id)
}

pub fn database(id: ConnId, name: &str) -> Node {
    Node::Db(id, name.into())
}

pub fn load_databases(app: &mut App, id: ConnId, names: &[&str]) {
    let names = names.iter().map(|n| n.to_string()).collect();
    let _ = app.update(Message::Worker(Response::Databases(id, Ok(names))));
}

pub fn load_tables(app: &mut App, id: ConnId, database: &str) {
    let tables = [
        ("address", TableKind::Table),
        ("customer", TableKind::Table),
        ("sales", TableKind::View),
    ];
    load_these(app, id, database, &tables);
}

pub fn load_these(app: &mut App, id: ConnId, database: &str, tables: &[(&str, TableKind)]) {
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
pub fn open_tree() -> (Window, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["audit", "orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    load_tables(&mut app, id, "orders");
    (Window::new(app, SIZE), id)
}

pub fn icon(window: &mut Window, icon: Icon) -> Rectangle {
    window
        .with_id(icon.id())
        .unwrap_or_else(|| panic!("no {icon:?}"))
}

/// The width of the navigator, up to where the next pane starts.
pub fn navigator_width(window: &Window) -> f32 {
    let layout = window.app.panes.layout();
    let regions = layout.pane_regions(3.0, 0.0, window.size);
    let first = regions.values().find(|r| r.x == 0.0).expect("a pane");
    first.width
}

pub fn near(seen: [u8; 3], color: Color) -> bool {
    let color = color.into_rgba8();
    (0..3).all(|i| seen[i].abs_diff(color[i]) < 8)
}

pub fn over(under: Color, look: iced::widget::container::Style) -> Color {
    match look.background {
        Some(iced::Background::Color(c)) => {
            datadam::ui::anim::mix(under, Color { a: 1.0, ..c }, c.a)
        }
        other => panic!("{other:?}"),
    }
}

/// The first text that starts so, before scrolling.
pub fn text_from(window: &mut Window, start: &'static str) -> Rectangle {
    let found = window.select(move |candidate: Candidate<'_>| match candidate {
        Candidate::Text {
            content, bounds, ..
        } if content.starts_with(start) => Some(bounds),
        _ => None,
    });
    *found.first().unwrap_or_else(|| panic!("no {start}"))
}

/// Whether something floats over the things around `at` with the mouse there.
pub fn has_tooltip(window: &mut Window, at: Rectangle, over: Rectangle) -> bool {
    window.move_to(Point::new(600.0, 400.0));
    let without = window.pixels(&Theme::Light, 1.0).part(over);
    window.move_to(at.center());
    window.pixels(&Theme::Light, 1.0).part(over) != without
}

/// Goes to a moment after a fold of `node` started.
pub fn after(window: &mut Window, node: &Node, ms: u64) {
    let at = window.app.folds[node].at + Duration::from_millis(ms);
    let _ = window.app.update(Message::Frame(at));
}

pub fn table(i: usize) -> String {
    format!("table_{i:04}")
}

/// The connection "Shop" with a database "orders" of `count` tables, all open.
pub fn many_tables(count: usize, size: (f32, f32)) -> (Window, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    load_databases(&mut app, id, &["orders"]);
    let _ = app.update(Message::Toggle(database(id, "orders")));
    load_many(&mut app, id, "orders", count);
    let mut window = Window::new(app, size);
    settle(&mut window);
    (window, id)
}

pub fn load_many(app: &mut App, id: ConnId, database: &str, count: usize) {
    let names: Vec<_> = (0..count).map(table).collect();
    let tables: Vec<_> = names.iter().map(|n| (&**n, TableKind::Table)).collect();
    load_these(app, id, database, &tables);
}

/// The next frame. As the real window, it goes on until nothing is told anymore.
pub fn settle(window: &mut Window) {
    for _ in 0..3 {
        let told = window.sent.len();
        window.redraw();
        if window.sent.len() == told {
            return;
        }
    }
    panic!("it goes on: {:?}", window.sent.last());
}

pub fn wheel(window: &mut Window, y: f32) {
    window.move_to(Point::new(100.0, 300.0));
    // Without a frame in between.
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -y };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
}

/// Where the tree is in the window.
pub fn tree_area(window: &Window) -> Rectangle {
    let layout = window.app.panes.layout();
    let size = window.size;
    let regions = layout.pane_regions(3.0, 0.0, size);
    let pane = *regions.values().find(|r| r.x == 0.0).expect("a pane");
    let header = window.bounds("Database Navigator").expect("the header");
    // Half the first row above its middle, with the filter in between.
    let top = header.y + 31.8 + 32.2;
    Rectangle {
        y: top,
        height: size.height - 6.0 - top,
        ..pane
    }
}

/// The middles of the names in view, checked to follow each other from the top
/// of the view to the bottom.
pub fn check_filled(window: &mut Window, what: &str) {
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

pub fn drawn(window: &Window) -> usize {
    let texts = window.texts();
    texts.iter().filter(|t| t.starts_with("table_")).count()
}

pub fn press(window: &mut Window, key: Named) {
    block_on(window.update(Message::NavKey { key, shift: false }));
    // The window never draws before the app heard where the view is now.
    settle(window);
}

/// Whether all of the row with this name is in view, and not behind the rows
/// that stay at the top.
pub fn row_in_view(window: &mut Window, label: &str) -> bool {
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

/// A connection with 30 databases, of which "db_10" has 200 tables. It is
/// closed, selected, and the last one in view. The app moves.
pub fn database_at_the_bottom() -> (Window, Node) {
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
pub fn hold(window: &mut Window, node: &Node) {
    let fold = window.app.folds.get_mut(node).expect("it folds");
    fold.at += Duration::from_secs(60);
}

/// Frames of a fold of `node`, up to its end.
pub fn fold(window: &mut Window, node: &Node, from: u64) {
    for ms in (from..200).step_by(20) {
        after(window, node, ms);
        settle(window);
        check_filled(window, &format!("after {ms} ms"));
    }
    window.app.folds.remove(node);
}

pub fn sibling(node: &Node, name: &str) -> Node {
    match node {
        Node::Db(id, _) => database(*id, name),
        other => panic!("{other:?}"),
    }
}

/// [`database_at_the_bottom`] with the one above it, or more, opening: their
/// tables are not there yet.
pub fn loading_above(names: &[&str]) -> (Window, Node) {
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

pub fn many(count: usize) -> Vec<TableInfo> {
    let info = |i| TableInfo {
        name: table(i),
        kind: TableKind::Table,
        engine: None,
        rows_estimate: None,
        comment: String::new(),
    };
    (0..count).map(info).collect()
}

pub fn tables_of(node: &Node, tables: Result<Vec<TableInfo>, String>) -> Message {
    match node {
        Node::Db(id, name) => Message::Worker(Response::Tables(*id, name.clone(), tables)),
        other => panic!("{other:?}"),
    }
}

/// The right edge of the tree.
pub fn tree_end(window: &Window) -> f32 {
    navigator_width(window) - 6.0
}

pub const AWAY: Point = Point::new(700.0, 300.0);

/// Without the noise of adding up large numbers.
pub fn rounded(place: Rectangle) -> [i32; 4] {
    [place.x, place.y, place.width, place.height].map(|v| (v * 10.0).round() as i32)
}
