use super::*;
use crate::ui::style;
use crate::ui::text_width::{measure, shorten_lines};
use datadam_core::domain::TableKind;
use iced::Size;

fn app() -> App {
    let mut app = App::new(datadam_core::testing::ports());
    app.motion.enabled = true;
    app
}

fn add(app: &mut App) -> ConnId {
    let mut connection = ConnectionConfig::new(DriverKind::MySql);
    connection.password = "secret".into();
    let id = connection.id;
    app.config.upsert(connection);
    let info = ServerInfo {
        version: "8.0.42".into(),
        flavor: DriverKind::MySql,
    };
    app.handle_response(Response::Connected(id, Ok(info)));
    id
}

fn db(id: ConnId, name: &str) -> Node {
    Node::Db(id, name.into())
}

fn databases(app: &mut App, id: ConnId, names: &[&str]) {
    let names = names.iter().map(|n| n.to_string()).collect();
    // Not by `update`, which would set the clock.
    app.handle_response(Response::Databases(id, Ok(names)));
}

fn tables(app: &mut App, id: ConnId, database: &str, count: usize) {
    let tables = (0..count)
        .map(|i| TableInfo {
            name: format!("t{i}"),
            kind: TableKind::Table,
            engine: None,
            rows_estimate: None,
            comment: String::new(),
        })
        .collect();
    app.handle_response(Response::Tables(id, database.into(), Ok(tables)));
}

/// Later than the last fold started.
fn wait(app: &mut App, ms: u64) {
    app.motion.now += Duration::from_millis(ms);
}

/// A connection with the databases a (with four tables) and b, both closed.
/// Nothing moves.
fn shop() -> (App, ConnId) {
    let mut app = app();
    let id = add(&mut app);
    app.toggle(Node::Conn(id));
    databases(&mut app, id, &["a", "b"]);
    tables(&mut app, id, "a", 4);
    wait(&mut app, 200);
    (app, id)
}

fn row<'a>(tree: &'a Tree, node: &Node) -> &'a TreeRow {
    let kind = RowKind::Node(node.clone());
    let found = tree.rows.iter().find(|r| r.kind == kind);
    found.unwrap_or_else(|| panic!("no {node:?}"))
}

fn check_places(tree: &Tree) {
    let mut top = 0.0;
    for row in &tree.rows {
        assert_eq!(row.top, top, "{row:?}");
        assert!(row.shown > 0.0 && row.shown <= row.height, "{row:?}");
        top += row.shown;
    }
    assert!((tree.height - top).abs() < 0.001, "{}, {top}", tree.height);
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn rows_follow_each_other_without_gaps() {
    let (mut app, id) = shop();
    let failed = add(&mut app);
    app.toggle(db(id, "a"));
    app.toggle(db(id, "b"));
    let error = ConnStatus::Failed("no route to host ".repeat(20));
    app.conns.get_mut(&failed).unwrap().status = error;
    app.toggle(Node::Conn(failed));
    wait(&mut app, 200);
    let tree = app.tree(200.0);
    check_places(&tree);
    let depths: Vec<_> = tree.rows.iter().map(|r| r.depth).collect();
    assert_eq!(depths, [0, 1, 2, 2, 2, 2, 1, 2, 0, 1, 1]);
    assert_eq!(tree.rows[3].parent, Some(db(id, "a")));
    assert_eq!(tree.rows[7].kind, RowKind::Busy("Loading tables…"));
    assert_eq!(tree.rows[10].kind, RowKind::Retry(failed));
    assert!(tree.rows.iter().all(|r| r.shown == r.height));
}

#[test]
fn halfway_a_fold_the_list_has_part_of_its_height() {
    let (mut app, id) = shop();
    app.toggle(db(id, "a"));
    for ms in [10, 20, 30] {
        wait(&mut app, ms);
        let part = app.folded(&db(id, "a"));
        assert!(part > 0.0 && part < 1.0);
        let tree = app.tree(200.0);
        check_places(&tree);
        // Below the connection, the database and a part of four tables.
        let below = row(&tree, &db(id, "b")).top;
        let list = (part * 4.0 * ROW).round();
        assert!(near(below, 2.0 * ROW + list), "{below}");
    }
}

#[test]
fn a_list_folds_inside_a_list_that_folds() {
    let (mut app, id) = shop();
    app.toggle(db(id, "a"));
    app.toggle(Node::Conn(id));
    wait(&mut app, 40);
    let inner = app.folded(&db(id, "a"));
    let outer = app.folded(&Node::Conn(id));
    assert!(inner > 0.0 && inner < 1.0 && outer > 0.0 && outer < 1.0);
    let tree = app.tree(200.0);
    check_places(&tree);
    let all = 2.0 * ROW + (inner * 4.0 * ROW).round();
    let shown = (outer * all).round();
    assert!(near(tree.height, ROW + shown), "{}", tree.height);
}

#[test]
fn a_click_halfway_turns_around_from_there() {
    let (mut app, id) = shop();
    let a = db(id, "a");
    app.toggle(a.clone());
    wait(&mut app, 40);
    let before = app.folded(&a);
    assert!(before > 0.0 && before < 1.0);
    app.toggle(a.clone());
    assert_eq!(app.folded(&a), before);
    assert_eq!(app.arrow_turned(&a), before);
    wait(&mut app, 40);
    assert!(app.folded(&a) < before);
    wait(&mut app, 100);
    assert_eq!(app.folded(&a), 0.0);
}

#[test]
fn a_list_folds_every_time_it_opens() {
    let (mut app, id) = shop();
    let a = db(id, "a");
    for end in [1.0, 0.0, 1.0, 0.0, 1.0] {
        app.toggle(a.clone());
        wait(&mut app, 1);
        let part = app.folded(&a);
        assert!(part > 0.0 && part < 1.0, "{part}");
        wait(&mut app, FOLD_MS);
        assert_eq!(app.folded(&a), end);
    }
    // Those that are done do not stay.
    app.toggle(db(id, "b"));
    assert_eq!(app.folds.len(), 1);
}

#[test]
fn connecting_from_the_menu_folds_open_too() {
    let mut app = app();
    let id = add(&mut app);
    databases(&mut app, id, &["a", "b"]);
    app.handle_action(Action::Connect(id));
    assert_eq!(app.folded(&Node::Conn(id)), 0.0);
    wait(&mut app, FOLD_MS);
    assert_eq!(app.folded(&Node::Conn(id)), 1.0);
}

#[test]
fn a_loaded_list_folds_open() {
    let (mut app, id) = shop();
    let b = db(id, "b");
    app.toggle(b.clone());
    wait(&mut app, 200);
    let loading = app.tree(200.0).height;
    tables(&mut app, id, "b", 10);
    assert!(app.folded(&b) < 1.0);
    // From the height of "Loading…", so nothing jumps, and the arrow is there.
    assert!(near(app.tree(200.0).height, loading));
    assert_eq!(app.arrow_turned(&b), 1.0);
    wait(&mut app, 200);
    assert_eq!(app.folded(&b), 1.0);
    assert!(near(app.tree(200.0).height, loading + 9.0 * ROW));

    // The same for the databases of a connection.
    let conn = Node::Conn(id);
    app.handle_action(Action::RefreshDatabases(id));
    assert_eq!(app.tree(200.0).height, 2.0 * ROW);
    databases(&mut app, id, &["c", "d", "e"]);
    assert!(app.folded(&conn) < 1.0);
    assert!(near(app.tree(200.0).height, 2.0 * ROW));
}

#[test]
fn a_list_that_arrives_for_a_closed_database_stays_closed() {
    let (mut app, id) = shop();
    let b = db(id, "b");
    app.toggle(b.clone());
    wait(&mut app, 200);
    app.toggle(b.clone());
    wait(&mut app, 200);
    tables(&mut app, id, "b", 10);
    for ms in [0, 40, 200] {
        wait(&mut app, ms);
        assert_eq!(app.folded(&b), 0.0);
        assert_eq!(app.tree(200.0).height, 3.0 * ROW);
    }
}

#[test]
fn without_animations_a_list_is_there_at_once() {
    let (mut app, id) = shop();
    app.motion.enabled = false;
    let b = db(id, "b");
    app.toggle(b.clone());
    assert_eq!((app.folded(&b), app.arrow_turned(&b)), (1.0, 1.0));
    tables(&mut app, id, "b", 10);
    assert_eq!(app.folded(&b), 1.0);
    assert_eq!(app.tree(200.0).height, 13.0 * ROW);
    app.toggle(b.clone());
    assert_eq!((app.folded(&b), app.arrow_turned(&b)), (0.0, 0.0));
    assert_eq!(app.tree(200.0).height, 3.0 * ROW);
}

#[test]
fn the_rows_of_a_disconnected_connection_go_at_once() {
    let (mut app, id) = shop();
    app.toggle(db(id, "a"));
    wait(&mut app, 40);
    app.disconnected(id);
    assert_eq!(app.tree(200.0).height, ROW);
    assert_eq!(app.arrow_turned(&Node::Conn(id)), 0.0);
    assert!(app.folds.is_empty());
}

#[test]
fn an_error_is_at_most_three_lines() {
    let size = Size::new(1.0, 1.0);
    drop(iced_test::Simulator::<()>::with_size(
        style::settings(),
        size,
        "",
    ));
    let mut app = app();
    let id = add(&mut app);
    app.toggle(Node::Conn(id));
    wait(&mut app, 200);
    let line = measure("x", style::size::SMALL, style::SANS, 200.0).height;
    let long = "Can't connect to the server\nat db.example:3306 ".repeat(20);
    let mut fail = |error: &str, width| {
        app.conns.get_mut(&id).unwrap().status = ConnStatus::Failed(error.into());
        let tree = app.tree(width);
        check_places(&tree);
        let RowKind::Error { all, shown } = &tree.rows[1].kind else {
            panic!("{:?}", tree.rows[1]);
        };
        // All of it is there for the tooltip.
        assert_eq!(all, error);
        (shown.clone(), tree.rows[1].height)
    };
    let (shown, height) = fail(&long, 200.0);
    assert!(
        height >= 3.0 * line && height < 4.0 * line + 4.0,
        "{height}"
    );
    assert!(shown.ends_with('…'));
    // It is what `shorten_lines` leaves of it.
    let start = shown.trim_end_matches('…');
    let flat = long.replace('\n', " ");
    assert!(flat.starts_with(start));
    assert!(!shorten_lines(&shown, 3, 200.0, style::size::SMALL, style::SANS).1);
    let (shown, height) = fail("no route", 200.0);
    assert_eq!(shown, "no route");
    assert_eq!(height, ROW);
    // Without a width there are the same rows.
    fail(&long, f32::INFINITY);
    assert_eq!(app.tree(f32::INFINITY).rows.len(), 3);
}

#[test]
fn databases_with_the_same_name_in_two_connections_fold_apart() {
    let (mut app, one) = shop();
    let two = add(&mut app);
    app.toggle(Node::Conn(two));
    databases(&mut app, two, &["a"]);
    tables(&mut app, two, "a", 4);
    wait(&mut app, 200);
    app.toggle(db(two, "a"));
    wait(&mut app, 40);
    assert_eq!(app.folded(&db(one, "a")), 0.0);
    assert!(app.folded(&db(two, "a")) > 0.0);
    let tree = app.tree(200.0);
    let tables = tree.rows.iter().filter(|r| r.depth == 2);
    let parents: Vec<_> = tables.map(|r| r.parent.clone()).collect();
    assert!(!parents.is_empty());
    assert!(parents.iter().all(|p| *p == Some(db(two, "a"))));
}

#[test]
fn the_arrow_keys_see_where_the_tree_goes() {
    let (mut app, id) = shop();
    let (conn, a, b) = (Node::Conn(id), db(id, "a"), db(id, "b"));
    app.toggle(a.clone());
    assert_eq!(app.navigator_nodes().len(), 7);
    wait(&mut app, 200);
    app.toggle(a.clone());
    assert_eq!(app.navigator_nodes(), [conn, a, b]);
}

#[test]
fn a_line_goes_from_an_open_node_down_to_its_last_row() {
    let (mut app, id) = shop();
    app.toggle(db(id, "a"));
    let lines = |app: &App| {
        let lines = app.tree(200.0).lines();
        let places = lines.into_iter().map(|l| (l.row, l.top, l.height));
        places.collect::<Vec<_>>()
    };
    wait(&mut app, 40);
    let part = (app.folded(&db(id, "a")) * 4.0 * ROW).round();
    let halfway = lines(&app);
    assert_eq!(halfway.len(), 2);
    assert!(near(halfway[0].2, 2.0 * ROW + part));
    assert!(near(halfway[1].2, part));
    wait(&mut app, 200);
    let conn = (0, ROW, 6.0 * ROW);
    assert_eq!(lines(&app), [conn, (1, 2.0 * ROW, 4.0 * ROW)]);
}

#[test]
fn the_level_of_the_selection_is_lit() {
    let (mut app, id) = shop();
    let (conn, a) = (Node::Conn(id), db(id, "a"));
    // Of the parent of a closed database, and of an open one itself.
    app.select(a.clone());
    assert_eq!(app.lit_level(), Some(conn.clone()));
    app.toggle(a.clone());
    assert_eq!(app.lit_level(), Some(a.clone()));
    app.select(Node::Table(id, "a".into(), "t1".into()));
    assert_eq!(app.lit_level(), Some(a));
    app.select(conn.clone());
    assert_eq!(app.lit_level(), Some(conn.clone()));
    app.toggle(conn);
    assert_eq!(app.lit_level(), None);
}

#[test]
fn the_rows_in_view_are_those_with_a_part_in_it() {
    let (mut app, id) = shop();
    app.toggle(db(id, "a"));
    wait(&mut app, 200);
    // Seven rows.
    let tree = app.tree(200.0);
    for (top, height, rows) in [
        (0.0, 2.0 * ROW, 0..2),
        (0.0, 2.0 * ROW + 1.0, 0..3),
        (ROW - 1.0, ROW, 0..2),
        (ROW, ROW, 1..2),
        (5.0 * ROW, 100.0 * ROW, 5..7),
        (-50.0, 51.0, 0..1),
        (-50.0, 1000.0, 0..7),
        (1000.0, 100.0, 7..7),
    ] {
        assert_eq!(tree.in_view(top, height), rows, "{top}, {height}");
    }
    // Also in the middle of folding.
    app.toggle(db(id, "a"));
    wait(&mut app, 30);
    let tree = app.tree(200.0);
    let last = tree.rows.last().expect("a row");
    assert_eq!(
        tree.in_view(last.top, 1.0),
        tree.rows.len() - 1..tree.rows.len()
    );
    assert!(Tree::default().in_view(0.0, 100.0).is_empty());
}

/// The rows that stay in a view from `top` on, as nodes.
fn pinned(app: &App, top: f32) -> Vec<(Node, f32)> {
    let tree = app.tree(200.0);
    let node = |(row, at): (usize, f32)| match &tree.rows[row].kind {
        RowKind::Node(node) => (node.clone(), at),
        other => panic!("{other:?}"),
    };
    tree.pinned(top).into_iter().map(node).collect()
}

#[test]
fn a_connection_and_a_database_stay_at_the_top() {
    let (mut app, id) = shop();
    let other = add(&mut app);
    tables(&mut app, id, "b", 3);
    app.toggle(db(id, "a"));
    app.toggle(db(id, "b"));
    wait(&mut app, 200);
    // Shop, a with 4 tables, b with 3 tables, and the other connection.
    let (shop, a, b) = (Node::Conn(id), db(id, "a"), db(id, "b"));
    let row = |rows: f32| rows * ROW;
    let both = |db: &Node, at| vec![(shop.clone(), 0.0), (db.clone(), at)];
    for (top, stay) in [
        // At its own place a row does not have to stay.
        (0.0, vec![]),
        (1.0, both(&a, 24.0)),
        (row(3.0), both(&a, 24.0)),
        // The last table of a is right below it.
        (row(4.0), both(&a, 24.0)),
        // The next database pushes it out, behind the connection.
        (row(4.0) + 1.0, both(&a, 23.0)),
        (row(5.0) - 1.0, both(&a, 1.0)),
        (row(5.0), vec![(shop.clone(), 0.0)]),
        (row(5.0) + 1.0, both(&b, 24.0)),
        // The next connection pushes out both.
        (row(9.0) - 1.0, both(&b, 1.0)),
        (row(9.0), vec![(shop.clone(), 0.0)]),
        (row(9.0) + 10.0, vec![(shop.clone(), -10.0)]),
        (row(10.0), vec![]),
        (row(10.0) + 10.0, vec![]),
    ] {
        assert_eq!(pinned(&app, top), stay, "{top}");
    }
    assert!(!app.is_open(&Node::Conn(other)));
    // A closed database does not stay, also not while its list is not all gone.
    app.toggle(a.clone());
    wait(&mut app, 20);
    let shown = (app.folded(&a) * row(4.0)).round();
    assert_eq!(pinned(&app, 1.0), both(&a, 24.0));
    assert_eq!(pinned(&app, row(1.0) + shown), vec![(shop.clone(), 0.0)]);
    wait(&mut app, 200);
    assert_eq!(pinned(&app, 1.0), vec![(shop, 0.0)]);
}
