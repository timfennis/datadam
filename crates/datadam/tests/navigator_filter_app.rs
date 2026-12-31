//! The field above the navigator that keeps the tables with some text in their name.

mod navigator;
mod window;

use std::sync::Arc;

use datadam::app::{Action, ActivePane, App, ConnStatus, Load, Message, Node};
use datadam::ui::navigator::filter_id;
use datadam::worker::Response;
use datadam_core::domain::{ConnId, ConnectionMode, TableKind};
use datadam_core::testing::{FakeConnector, FakeDatabase};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Modifiers};
use iced::widget::operation;
use iced::{Event, mouse, window as iced_window};
use iced_test::futures::futures::executor::block_on;
use iced_test::simulator::typewrite;
use navigator::*;
use window::Window;

const NOTHING: &str = "No loaded table matches";

fn table_node(id: ConnId, database: &str, name: &str) -> Node {
    Node::Table(id, database.into(), name.into())
}

fn filter(app: &mut App, text: &str) {
    let _ = app.update(Message::NavigatorFilter(text.into()));
}

/// The connection Shop with the databases audit (loaded), old (not loaded), and
/// orders (loaded). All is closed.
fn closed() -> (App, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    load_databases(&mut app, id, &["audit", "old", "orders"]);
    let audit = [
        ("log", TableKind::Table),
        ("Customer_log", TableKind::Table),
    ];
    load_these(&mut app, id, "audit", &audit);
    load_tables(&mut app, id, "orders");
    (app, id)
}

/// The same with the connection and "orders" open.
fn opened() -> (App, ConnId) {
    let (mut app, id) = closed();
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    let _ = app.update(Message::Toggle(database(id, "orders")));
    app.selected = None;
    (app, id)
}

/// The names in the tree, from the top down.
fn names(app: &App) -> Vec<String> {
    let name = |node| match node {
        Node::Conn(id) => app.conn_name(id),
        Node::Db(_, name) | Node::Table(_, _, name) => name,
    };
    app.navigator_nodes().into_iter().map(name).collect()
}

fn type_text(window: &mut Window, text: &str) {
    window.send(typewrite(text).collect());
}

/// Whether what is typed goes to the field.
fn has_focus(window: &mut Window) -> bool {
    let before = window.app.nav_filter.clone();
    type_text(window, "q");
    let typed = window.app.nav_filter != before;
    if typed {
        window.key(Named::Backspace);
        assert_eq!(window.app.nav_filter, before);
    }
    typed
}

fn focus(window: &mut Window) {
    block_on(window.finish(operation::focus(filter_id())));
    assert!(has_focus(window));
}

/// As the real window: the field gets the key first, and then the app.
fn escape(window: &mut Window) {
    window.key(Named::Escape);
    block_on(window.update(Message::Escape));
}

#[test]
fn it_shows_tables_and_views_with_the_text_in_any_case() {
    let (mut app, _) = opened();
    for text in ["cust", "CUST", "Cust"] {
        filter(&mut app, text);
        let expected = ["Shop", "audit", "Customer_log", "old", "orders", "customer"];
        assert_eq!(names(&app), expected, "{text}");
    }
    filter(&mut app, "ALE");
    assert_eq!(names(&app), ["Shop", "old", "orders", "sales"]);
}

#[test]
fn it_ignores_case_outside_ascii_too() {
    let (mut app, id) = opened();
    let tables = [("ΟΔΟΣ", TableKind::Table), ("Größe", TableKind::Table)];
    load_these(&mut app, id, "orders", &tables);
    for (text, found) in [("οδοσ", "ΟΔΟΣ"), ("GRÖ", "Größe")] {
        filter(&mut app, text);
        assert_eq!(names(&app), ["Shop", "old", "orders", found]);
    }
}

#[test]
fn the_count_says_3_of_29() {
    let (mut app, id) = opened();
    let mut tables: Vec<_> = (0..26).map(table).collect();
    tables.extend(["order", "order_line", "reorder"].map(String::from));
    let tables: Vec<_> = tables.iter().map(|n| (&**n, TableKind::Table)).collect();
    load_these(&mut app, id, "orders", &tables);
    filter(&mut app, "order");
    let mut window = Window::new(app, SIZE);
    assert!(window.shows("3 of 29"));
    filter(&mut window.app, "");
    assert!(window.shows("29") && !window.shows("3 of 29"));
}

#[test]
fn spaces_around_it_do_not_count_and_percent_is_plain_text() {
    let (mut app, id) = opened();
    let tables = [
        ("a%b", TableKind::Table),
        ("ab", TableKind::Table),
        ("a_b", TableKind::Table),
        ("two words", TableKind::Table),
    ];
    load_these(&mut app, id, "orders", &tables);
    for (text, found) in [
        ("  a_b ", "a_b"),
        ("%", "a%b"),
        ("_", "a_b"),
        (" o w ", "two words"),
    ] {
        filter(&mut app, text);
        assert_eq!(names(&app).last().unwrap(), found, "{text}");
        // What was typed stays in the field.
        assert_eq!(app.nav_filter, text);
    }
    let all = {
        filter(&mut app, "");
        names(&app)
    };
    filter(&mut app, "   ");
    assert_eq!(names(&app), all);
}

#[test]
fn matches_show_in_a_closed_database_and_a_closed_connection() {
    let (mut app, _) = closed();
    assert_eq!(names(&app), ["Shop"]);
    filter(&mut app, "address");
    assert_eq!(names(&app), ["Shop", "old", "orders", "address"]);
    // At once.
    assert!(app.folds.is_empty());
}

#[test]
fn a_loaded_database_without_a_match_is_hidden_and_one_not_loaded_stays() {
    let (mut app, id) = opened();
    let other = add(&mut app, "Other", ConnectionMode::Normal);
    filter(&mut app, "sales");
    assert_eq!(names(&app), ["Shop", "old", "orders", "sales", "Other"]);
    filter(&mut app, "nowhere");
    assert_eq!(names(&app), ["Shop", "old", "Other"]);
    // One that failed or loads is not loaded either.
    let state = app.conns.get_mut(&id).unwrap();
    state.tables.insert("audit".into(), Load::Loading);
    state
        .tables
        .insert("orders".into(), Load::Failed("gone".into()));
    assert_eq!(names(&app), ["Shop", "audit", "old", "orders", "Other"]);
    // What was known of a connection that is gone does not open it.
    filter(&mut app, "log");
    app.conns.get_mut(&id).unwrap().status = ConnStatus::Disconnected;
    assert!(!app.is_open(&database(id, "audit")) && !app.is_open(&Node::Conn(other)));
}

#[test]
fn folding_by_hand_lasts_until_the_text_changes() {
    let (mut app, id) = closed();
    let audit = database(id, "audit");
    filter(&mut app, "log");
    let all = names(&app);
    let _ = app.update(Message::Toggle(audit.clone()));
    assert_eq!(names(&app), ["Shop", "audit", "old"]);
    // Spaces are no change, and it opens again by hand too.
    filter(&mut app, "log ");
    assert!(!app.is_open(&audit));
    let _ = app.update(Message::Toggle(audit.clone()));
    assert_eq!(names(&app), all);
    // The keys do the same.
    let left = Message::NavigatorKey {
        key: Named::ArrowLeft,
        in_filter: false,
    };
    let _ = app.update(left);
    assert!(!app.is_open(&audit));
    filter(&mut app, "lo");
    assert_eq!(names(&app), all);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    assert_eq!(names(&app), ["Shop"]);
    filter(&mut app, "log");
    assert_eq!(names(&app), all);
}

#[test]
fn clearing_brings_back_what_was_open() {
    let (mut app, id) = opened();
    let before = names(&app);
    filter(&mut app, "cust");
    // Folding what was open does not last either.
    let _ = app.update(Message::Toggle(database(id, "orders")));
    app.selected = None;
    filter(&mut app, "");
    assert_eq!(names(&app), before);
    assert!(app.folds.is_empty());
    // Of the selected row only what is above it opens.
    app.selected = Some(database(id, "audit"));
    filter(&mut app, "cust");
    filter(&mut app, " ");
    assert_eq!(names(&app), before);
}

#[test]
fn clearing_does_not_open_a_connection_that_is_gone() {
    let (mut app, id) = opened();
    filter(&mut app, "address");
    let _ = app.update(Message::Select(table_node(id, "orders", "address")));
    let _ = app.update(Message::Do(Action::Disconnect(id)));
    filter(&mut app, "");
    assert!(!app.is_open(&Node::Conn(id)));
    assert_eq!(names(&app), ["Shop"]);
}

#[test]
fn clearing_does_not_open_a_database_for_a_table_that_is_gone() {
    let (mut app, id) = opened();
    let before = names(&app);
    app.selected = Some(table_node(id, "audit", "dropped"));
    filter(&mut app, "address");
    filter(&mut app, "");
    assert_eq!(names(&app), before);
}

/// "Shop" with 40 databases of which "db_20" has 300 tables. All of it is
/// closed, or the connection and that database are open.
fn large(open: bool) -> (Window, ConnId) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let databases: Vec<_> = (0..40).map(|i| format!("db_{i:02}")).collect();
    let databases: Vec<_> = databases.iter().map(String::as_str).collect();
    load_databases(&mut app, id, &databases);
    load_many(&mut app, id, "db_20", 300);
    if open {
        let _ = app.update(Message::Toggle(Node::Conn(id)));
        let _ = app.update(Message::Toggle(database(id, "db_20")));
    }
    app.selected = None;
    let mut window = Window::new(app, SMALLEST);
    settle(&mut window);
    (window, id)
}

#[test]
fn clearing_keeps_the_selected_table_in_view() {
    for open in [false, true] {
        for scrolled_away in [false, true] {
            let what = format!("{open}, {scrolled_away}");
            let (mut window, id) = large(open);
            filter(&mut window.app, "table_015");
            settle(&mut window);
            let name = table(155);
            let row = window.visible(&name).expect("the row");
            window.click_at(row.center());
            settle(&mut window);
            assert_eq!(
                window.app.selected,
                Some(table_node(id, "db_20", &name)),
                "{what}"
            );
            let before = window.visible(&name).expect("the row").center_y();
            if scrolled_away {
                wheel(&mut window, -10_000.0);
                settle(&mut window);
                assert!(!row_in_view(&mut window, &name), "{what}");
            }
            filter(&mut window.app, "");
            settle(&mut window);
            assert!(row_in_view(&mut window, &name), "{what}");
            assert!(window.shows(&table(156)), "{what}");
            if !scrolled_away {
                // It did not even move.
                let after = window.visible(&name).unwrap().center_y();
                assert!((after - before).abs() < 1.0, "{what}: {before}, {after}");
            }
            check_filled(&mut window, &what);
        }
    }
}

#[test]
fn clearing_shows_a_selected_table_that_was_hidden() {
    let (mut window, id) = large(true);
    let _ = window
        .app
        .update(Message::Select(table_node(id, "db_20", &table(200))));
    filter(&mut window.app, "table_0001");
    settle(&mut window);
    assert!(!window.shows(&table(200)));
    filter(&mut window.app, "");
    settle(&mut window);
    assert!(row_in_view(&mut window, &table(200)));
}

#[test]
fn typing_brings_a_match_in_view() {
    // The first one, wherever the view was.
    for scroll in [0.0, 100_000.0] {
        let (mut window, _) = large(true);
        wheel(&mut window, scroll);
        settle(&mut window);
        filter(&mut window.app, "table_01");
        settle(&mut window);
        assert!(row_in_view(&mut window, &table(100)), "{scroll}");
        check_filled(&mut window, "filtered");
    }
    // The selected one, when it has the text.
    let (mut window, id) = large(true);
    let _ = window
        .app
        .update(Message::Select(table_node(id, "db_20", &table(150))));
    for text in ["table", "table_01", "table_015"] {
        filter(&mut window.app, text);
        settle(&mut window);
        assert!(row_in_view(&mut window, &table(150)), "{text}");
    }
    // Those below a selected database that stayed at the top.
    let (mut window, id) = large(true);
    let _ = window.app.update(Message::Select(database(id, "db_20")));
    wheel(&mut window, 3000.0);
    settle(&mut window);
    filter(&mut window.app, "table_029");
    settle(&mut window);
    assert!(row_in_view(&mut window, "db_20"));
    assert!(row_in_view(&mut window, &table(290)));
}

#[test]
fn what_was_loaded_meanwhile_stays_open() {
    // Opened while there is a filter, in a connection that is only open for it.
    let (mut app, id) = closed();
    filter(&mut app, "cust");
    let _ = app.update(Message::Toggle(database(id, "old")));
    load_tables(&mut app, id, "old");
    let _ = app.update(Message::Select(Node::Conn(id)));
    let found = [
        "Shop",
        "audit",
        "Customer_log",
        "old",
        "customer",
        "orders",
        "customer",
    ];
    assert_eq!(names(&app), found);
    filter(&mut app, "");
    let after = [
        "Shop", "audit", "old", "address", "customer", "sales", "orders",
    ];
    assert_eq!(names(&app), after);

    // Without a match, and then hidden by another text.
    let (mut app, id) = closed();
    filter(&mut app, "log");
    let _ = app.update(Message::Toggle(database(id, "old")));
    load_tables(&mut app, id, "old");
    filter(&mut app, "lo");
    assert_eq!(names(&app), ["Shop", "audit", "log", "Customer_log"]);
    app.selected = None;
    filter(&mut app, "");
    assert_eq!(names(&app), after);

    // Asked for before the filter, and then closed.
    let (mut app, id) = opened();
    let _ = app.update(Message::Toggle(database(id, "old")));
    let _ = app.update(Message::Toggle(database(id, "old")));
    filter(&mut app, "sales");
    load_tables(&mut app, id, "old");
    assert_eq!(names(&app), ["Shop", "old", "sales", "orders", "sales"]);
    app.selected = None;
    filter(&mut app, "");
    assert!(app.is_open(&database(id, "old")));

    // A refresh of one that is only open for its match.
    let (mut app, id) = closed();
    filter(&mut app, "sales");
    let _ = app.update(Message::Do(Action::LoadTables(id, "orders".into())));
    assert!(app.is_open(&database(id, "orders")));
    load_tables(&mut app, id, "orders");
    filter(&mut app, "");
    assert!(app.is_open(&database(id, "orders")) && app.is_open(&Node::Conn(id)));
}

#[test]
fn what_was_connected_meanwhile_stays_open() {
    let (mut app, _) = closed();
    let other = add(&mut app, "Other", ConnectionMode::Normal);
    filter(&mut app, "sales");
    let _ = app.update(Message::Toggle(Node::Conn(other)));
    let _ = app.update(Message::Worker(Response::Connected(other, Ok(info()))));
    load_databases(&mut app, other, &["shop"]);
    app.selected = None;
    filter(&mut app, "");
    assert_eq!(names(&app), ["Shop", "Other", "shop"]);
}

#[test]
fn what_connects_when_the_text_changes_stays_open() {
    let (mut app, _) = closed();
    let other = add(&mut app, "Other", ConnectionMode::Normal);
    filter(&mut app, "sales");
    let _ = app.update(Message::Toggle(Node::Conn(other)));
    app.selected = None;
    filter(&mut app, "");
    assert!(app.is_open(&Node::Conn(other)));

    // The same after a question for its password.
    let (mut app, _) = closed();
    let other = add(&mut app, "Other", ConnectionMode::Normal);
    let mut asks = app.config.get(other).unwrap().clone();
    (asks.password, asks.save_password) = (String::new(), false);
    app.config.upsert(asks);
    filter(&mut app, "sales");
    let _ = app.update(Message::Toggle(Node::Conn(other)));
    assert!(app.password_prompt.is_some());
    let _ = app.update(Message::PromptSubmit);
    app.selected = None;
    filter(&mut app, "");
    assert!(app.is_open(&Node::Conn(other)));

    // Opened when it already connects, or already loads its databases.
    for connected_before in [false, true] {
        let (mut app, _) = closed();
        let other = add(&mut app, "Other", ConnectionMode::Normal);
        let connected = Message::Worker(Response::Connected(other, Ok(info())));
        app.conns.entry(other).or_default().status = ConnStatus::Connecting;
        if connected_before {
            let _ = app.update(connected.clone());
        }
        filter(&mut app, "sales");
        let _ = app.update(Message::Toggle(Node::Conn(other)));
        if !connected_before {
            let _ = app.update(connected);
        }
        load_databases(&mut app, other, &["shop"]);
        app.selected = None;
        filter(&mut app, "");
        assert!(app.is_open(&Node::Conn(other)), "{connected_before}");
    }
}

/// Nothing connects or loads for it, so it is as before after that.
#[test]
fn a_connection_opened_by_hand_is_closed_again_after_the_filter() {
    for (text, selected) in [("", true), ("", false), ("sale", true)] {
        let (mut app, _) = closed();
        let other = add(&mut app, "Other", ConnectionMode::Normal);
        let _ = app.update(Message::Worker(Response::Connected(other, Ok(info()))));
        load_databases(&mut app, other, &["shop"]);
        filter(&mut app, "sales");
        let _ = app.update(Message::Toggle(Node::Conn(other)));
        assert_eq!(names(&app).last().unwrap(), "shop");
        // Spaces are no change.
        filter(&mut app, " sales");
        assert!(app.is_open(&Node::Conn(other)));
        if !selected {
            app.selected = None;
        }
        filter(&mut app, text);
        assert!(!app.is_open(&Node::Conn(other)), "{text}, {selected}");
        assert_eq!(names(&app).last().unwrap(), "Other");
    }
}

#[test]
fn a_database_opened_by_hand_without_a_match_stays_until_the_text_changes() {
    let (mut app, id) = closed();
    let other = add(&mut app, "Other", ConnectionMode::Normal);
    let old = database(id, "old");
    filter(&mut app, "log");
    let _ = app.update(Message::Toggle(old.clone()));
    load_tables(&mut app, id, "old");
    let all = ["Shop", "audit", "log", "Customer_log", "old", "Other"];
    assert_eq!(names(&app), all);
    assert!(app.is_open(&old));
    let mut window = Window::new(app, SIZE);
    assert!(window.shows("0 of 3"));

    // The keys go on from there.
    press(&mut window, Named::ArrowDown);
    assert_eq!(window.app.selected, Some(Node::Conn(other)));
    press(&mut window, Named::ArrowUp);
    assert_eq!(window.app.selected, Some(old.clone()));
    // Folded by hand it stays too, and it opens again.
    for open in [false, true] {
        press(&mut window, Named::Enter);
        assert_eq!(window.app.is_open(&old), open);
        assert_eq!(names(&window.app), all);
    }
    // So does a refresh.
    let refresh = Action::LoadTables(id, "old".into());
    let _ = window.app.update(Message::Do(refresh));
    load_tables(&mut window.app, id, "old");
    filter(&mut window.app, "log ");
    assert_eq!(names(&window.app), all);
    press(&mut window, Named::ArrowUp);
    let above = table_node(id, "audit", "Customer_log");
    assert_eq!(window.app.selected, Some(above));

    let _ = window.app.update(Message::Select(old));
    filter(&mut window.app, "lo");
    let without = ["Shop", "audit", "log", "Customer_log", "Other"];
    assert_eq!(names(&window.app), without);
    // Also with the text it had.
    filter(&mut window.app, "log");
    assert_eq!(names(&window.app), without);
}

#[test]
fn what_was_folded_or_opened_by_hand_is_forgotten_with_the_connection() {
    let (mut app, id) = closed();
    filter(&mut app, "sales");
    let _ = app.update(Message::Toggle(database(id, "orders")));
    let _ = app.update(Message::Toggle(database(id, "old")));
    load_these(&mut app, id, "old", &[("log", TableKind::Table)]);
    assert_eq!(names(&app), ["Shop", "old", "orders"]);
    let _ = app.update(Message::Do(Action::Disconnect(id)));
    assert_eq!(names(&app), ["Shop"]);

    let _ = app.update(Message::Worker(Response::Connected(id, Ok(info()))));
    load_databases(&mut app, id, &["old", "orders"]);
    load_these(&mut app, id, "old", &[("log", TableKind::Table)]);
    load_tables(&mut app, id, "orders");
    assert_eq!(names(&app), ["Shop", "orders", "sales"]);
}

/// "Shop" with 30 databases, and the last one in view selected with the keys.
/// Only "db_02" is loaded, with a table "match".
fn selected_at_the_bottom(text: &str) -> (Window, ConnId, String) {
    let (mut app, id) = connected("Shop", ConnectionMode::Normal);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    let databases: Vec<_> = (0..30).map(|i| format!("db_{i:02}")).collect();
    let databases: Vec<_> = databases.iter().map(String::as_str).collect();
    load_databases(&mut app, id, &databases);
    load_these(&mut app, id, "db_02", &[("match", TableKind::Table)]);
    filter(&mut app, text);
    let mut window = Window::new(app, SMALLEST);
    settle(&mut window);
    for _ in 0..20 {
        press(&mut window, Named::ArrowDown);
    }
    let Some(Node::Db(_, name)) = window.app.selected.clone() else {
        panic!("{:?}", window.app.selected);
    };
    let area = tree_area(&window);
    let row = window.visible(&name).expect("the row");
    assert!(area.y + area.height - row.center_y() < 14.0, "{row:?}");
    (window, id, name)
}

fn check_calm(window: &mut Window) {
    let told = window.sent.len();
    window.redraw();
    assert_eq!(window.sent.len(), told, "{:?}", window.sent.last());
}

/// The line that says so takes room from the tree.
#[test]
fn the_selected_row_stays_in_view_when_nothing_is_found() {
    for animate in [false, true] {
        let (mut window, _, name) = selected_at_the_bottom("");
        window.app.motion.enabled = animate;
        filter(&mut window.app, "zzz");
        settle(&mut window);
        assert!(window.shows(NOTHING));
        assert!(row_in_view(&mut window, &name), "{animate}");
        check_calm(&mut window);
    }
}

#[test]
fn the_selected_row_stays_in_view_when_the_last_match_goes() {
    for animate in [false, true] {
        let (mut window, id, name) = selected_at_the_bottom("match");
        window.app.motion.enabled = animate;
        assert!(!window.shows(NOTHING));
        // While it loads there is no match either.
        let refresh = Action::LoadTables(id, "db_02".into());
        let _ = window.app.update(Message::Do(refresh));
        settle(&mut window);
        assert!(window.shows(NOTHING));
        assert!(row_in_view(&mut window, &name), "{animate}: loading");

        // The list comes without a frame in between.
        let (mut window, id, name) = selected_at_the_bottom("match");
        window.app.motion.enabled = animate;
        load_tables(&mut window.app, id, "db_02");
        settle(&mut window);
        assert!(window.shows(NOTHING));
        assert!(row_in_view(&mut window, &name), "{animate}: arrived");
        check_calm(&mut window);
    }
}

#[test]
fn the_selected_row_stays_in_view_in_a_lower_window() {
    let (mut window, _, name) = selected_at_the_bottom("");
    for step in 0..12 {
        window.size.height -= 7.3;
        settle(&mut window);
        assert!(row_in_view(&mut window, &name), "{step}");
        check_calm(&mut window);
    }
    // Not when the user scrolled away from it, also not to a part of it.
    for by in [-1000.0, -10.0] {
        let (mut window, _, _) = selected_at_the_bottom("");
        wheel(&mut window, by);
        settle(&mut window);
        let top = window.app.nav_view.top;
        window.size.height -= 30.0;
        settle(&mut window);
        assert_eq!(window.app.nav_view.top, top, "{by}");
        // Nor does it come back later.
        filter(&mut window.app, " ");
        window.size.height -= 30.0;
        settle(&mut window);
        assert_eq!(window.app.nav_view.top, top, "{by}");
    }
    // Nor does one that only stays at the top bring back its own place.
    let (mut window, id) = large(true);
    let _ = window.app.update(Message::Select(Node::Conn(id)));
    wheel(&mut window, 3000.0);
    settle(&mut window);
    let top = window.app.nav_view.top;
    assert!(top > 2000.0);
    window.size.height -= 30.0;
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, top);
    // Scrolling while it gets lower goes where the user wants.
    let (mut window, _, name) = selected_at_the_bottom("");
    window.move_to(iced::Point::new(100.0, 300.0));
    let top = window.app.nav_view.top;
    window.size.height -= 30.0;
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: 50.0 };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, top - 50.0);
    assert!(!row_in_view(&mut window, &name));
}

/// Everything the app sends goes through its tasks: this does them.
#[tokio::test]
async fn it_asks_the_server_for_nothing() {
    let server = Arc::new(FakeDatabase::default());
    let connector = Arc::new(FakeConnector::to(server.clone()));
    let ports = datadam_core::ports::Ports {
        connector: connector.clone(),
        ..datadam_core::testing::ports()
    };
    let mut app = App::new(ports);
    app.motion.enabled = false;
    let id = add(&mut app, "Shop", ConnectionMode::Normal);
    let closed = add(&mut app, "Closed", ConnectionMode::Normal);
    let mut window = Window::new(app, SIZE);
    window.update(Message::Toggle(Node::Conn(id))).await;
    load_databases(&mut window.app, id, &["audit", "old", "orders"]);
    load_tables(&mut window.app, id, "orders");
    window.update(Message::Toggle(Node::Conn(id))).await;
    assert_eq!(connector.connects.lock().unwrap().len(), 1);
    // The fake counts: it was asked for its databases.
    let listed = server.listed.lock().unwrap().clone();
    assert_eq!(listed, ["databases"]);

    for text in ["c", "cust", "nowhere", "", "sales", ""] {
        let logged = window.app.log.len();
        window.update(Message::NavigatorFilter(text.into())).await;
        settle(&mut window);
        assert_eq!(window.app.log.len(), logged, "{text}");
        let state = &window.app.conns[&id];
        assert!(!state.is_busy(), "{text}");
        assert!(!state.tables.contains_key("audit") && !state.tables.contains_key("old"));
        assert!(!window.app.conns.contains_key(&closed), "{text}");
        assert_eq!(*server.listed.lock().unwrap(), listed, "{text}");
    }
    assert_eq!(connector.connects.lock().unwrap().len(), 1);
    assert!(server.executed.lock().unwrap().is_empty());
}

fn ctrl_f() -> Event {
    let key = keyboard::Key::Character("f".into());
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::COMMAND,
        text: None,
        repeat: false,
    })
}

fn sql_tab(app: &mut App, conn: ConnId) {
    let _ = app.update(Message::Do(Action::OpenSql {
        conn,
        database: None,
        sql: String::new(),
    }));
}

#[test]
fn ctrl_f_goes_to_the_field_only_from_the_navigator() {
    let (mut app, id) = opened();
    sql_tab(&mut app, id);
    let mut window = Window::new(app, SIZE);
    assert!(!has_focus(&mut window));
    // No widget uses the key itself.
    window.sent.clear();
    window.send(vec![ctrl_f()]);
    assert!(window.sent.is_empty(), "{:?}", window.sent);

    let _ = window.app.update(Message::PaneClicked(ActivePane::Editor));
    block_on(window.update(Message::FocusNavigatorFilter));
    assert!(!has_focus(&mut window));
    let _ = window
        .app
        .update(Message::PaneClicked(ActivePane::Navigator));
    let _ = window.app.update(Message::Do(Action::EditConnection(id)));
    block_on(window.update(Message::FocusNavigatorFilter));
    assert!(!has_focus(&mut window));
    window.app.dialog = None;
    block_on(window.update(Message::FocusNavigatorFilter));
    assert!(has_focus(&mut window));
}

/// Those get the keys, although the navigator counts as active without rows.
#[test]
fn ctrl_f_in_a_field_of_a_tab_stays_there() {
    let (mut app, id) = opened();
    let _ = app.update(Message::Do(Action::OpenData {
        conn: id,
        database: "orders".into(),
        table: "address".into(),
    }));
    let tab = app.active_tab.expect("the tab");
    let mut window = Window::new(app, SIZE);
    for (i, field) in datadam::ui::tabs::data_fields(tab).into_iter().enumerate() {
        block_on(window.finish(operation::focus(field)));
        assert_eq!(window.app.active_pane(), ActivePane::Navigator);
        block_on(window.update(Message::FocusNavigatorFilter));
        // The focus is still somewhere, and not in the filter.
        assert!(window.focus_in_view.is_some(), "{i}");
        assert!(!has_focus(&mut window), "{i}");
    }
    // Without the focus on one of them it goes to the filter.
    let unfocus = iced::advanced::widget::operation::focusable::unfocus();
    block_on(window.finish(iced::advanced::widget::operate(unfocus)));
    block_on(window.update(Message::FocusNavigatorFilter));
    assert!(has_focus(&mut window));
}

#[test]
fn down_goes_to_the_first_match_and_leaves_the_field() {
    let (app, id) = closed();
    let mut window = Window::new(app, SIZE);
    focus(&mut window);
    type_text(&mut window, "cust");
    // The other keys do nothing in the tree.
    for key in [Named::ArrowUp, Named::Enter] {
        press(&mut window, key);
        assert_eq!(window.app.selected, None);
        assert!(has_focus(&mut window), "{key:?}");
    }
    press(&mut window, Named::ArrowDown);
    let first = table_node(id, "audit", "Customer_log");
    assert_eq!(window.app.selected, Some(first));
    assert!(!has_focus(&mut window));
    // From here on the tree has the keys.
    press(&mut window, Named::ArrowDown);
    assert_eq!(window.app.selected, Some(database(id, "old")));

    // Far below what is in view.
    let (mut window, id) = large(true);
    focus(&mut window);
    type_text(&mut window, "table_02");
    wheel(&mut window, -10_000.0);
    settle(&mut window);
    press(&mut window, Named::ArrowDown);
    assert_eq!(
        window.app.selected,
        Some(table_node(id, "db_20", &table(200)))
    );
    assert!(row_in_view(&mut window, &table(200)));
}

#[test]
fn down_without_a_table_to_go_to() {
    // Nothing matches: it stays in the field.
    let (app, id) = closed();
    let mut window = Window::new(app, SIZE);
    focus(&mut window);
    type_text(&mut window, "nowhere");
    press(&mut window, Named::ArrowDown);
    assert_eq!(window.app.selected, None);
    assert!(has_focus(&mut window));

    // The matches are folded away: to what they are below.
    filter(&mut window.app, "sales");
    let _ = window.app.update(Message::Toggle(database(id, "orders")));
    window.app.selected = None;
    press(&mut window, Named::ArrowDown);
    assert_eq!(window.app.selected, Some(database(id, "orders")));
    assert!(!has_focus(&mut window));

    // Without a filter to the row that was selected, or the first one.
    for (selected, goes_to) in [
        (Some(database(id, "old")), database(id, "old")),
        (None, Node::Conn(id)),
    ] {
        let _ = window.app.update(Message::Toggle(Node::Conn(id)));
        filter(&mut window.app, "");
        if !window.app.is_open(&Node::Conn(id)) {
            let _ = window.app.update(Message::Toggle(Node::Conn(id)));
        }
        window.app.selected = selected;
        focus(&mut window);
        press(&mut window, Named::ArrowDown);
        assert_eq!(window.app.selected, Some(goes_to));
        assert!(!has_focus(&mut window));
    }
}

#[test]
fn keys_work_when_the_selected_row_is_hidden() {
    for key in [
        Named::ArrowUp,
        Named::ArrowDown,
        Named::ArrowLeft,
        Named::ArrowRight,
        Named::Enter,
    ] {
        let (mut app, id) = opened();
        app.selected = Some(table_node(id, "orders", "address"));
        filter(&mut app, "sales");
        let mut window = Window::new(app, SIZE);
        press(&mut window, key);
        assert_eq!(window.app.selected, Some(Node::Conn(id)), "{key:?}");
        assert!(window.app.tabs.is_empty());
    }
}

#[test]
fn escape_clears_and_then_leaves() {
    let (mut app, id) = opened();
    sql_tab(&mut app, id);
    let mut window = Window::new(app, SIZE);
    window.click("Filter tables");
    assert!(has_focus(&mut window));
    type_text(&mut window, "cust");
    escape(&mut window);
    assert_eq!(window.app.nav_filter, "");
    assert!(has_focus(&mut window));
    escape(&mut window);
    assert!(!has_focus(&mut window));

    // What lies on top closes first, and other panes keep it for themselves.
    filter(&mut window.app, "cust");
    let _ = window.app.update(Message::Do(Action::EditConnection(id)));
    escape(&mut window);
    assert!(window.app.dialog.is_none());
    assert_eq!(window.app.nav_filter, "cust");
    let _ = window.app.update(Message::PaneClicked(ActivePane::Editor));
    escape(&mut window);
    assert_eq!(window.app.nav_filter, "cust");
}

/// The navigator gets the keys when a data tab has no rows, but Escape in a
/// field of that tab is not for the filter.
#[test]
fn escape_in_a_field_of_a_tab_leaves_the_filter_alone() {
    let (mut app, id) = opened();
    let _ = app.update(Message::Do(Action::OpenData {
        conn: id,
        database: "orders".into(),
        table: "address".into(),
    }));
    filter(&mut app, "cust");
    let mut window = Window::new(app, SIZE);
    window.click("WHERE");
    assert_eq!(window.app.active_pane(), ActivePane::Navigator);
    escape(&mut window);
    assert_eq!(window.app.nav_filter, "cust");
    assert!(!has_focus(&mut window));
}

#[test]
fn tab_goes_to_the_next_pane() {
    let (mut app, id) = opened();
    sql_tab(&mut app, id);
    let mut window = Window::new(app, SIZE);
    focus(&mut window);
    window.sent.clear();
    // The field does not use the key.
    window.key(Named::Tab);
    assert!(window.sent.is_empty(), "{:?}", window.sent);
    press(&mut window, Named::Tab);
    assert_eq!(window.app.active_pane(), ActivePane::Editor);
    assert!(!has_focus(&mut window));
}

#[test]
fn nothing_found_says_so() {
    let (mut app, _) = opened();
    filter(&mut app, "sales");
    let mut window = Window::new(app, SIZE);
    assert!(!window.shows(NOTHING));
    filter(&mut window.app, "nowhere");
    assert!(window.shows(NOTHING));
    // The connection and what is not loaded are still there.
    assert!(window.shows("Shop") && window.shows("old"));
    for text in ["", "  "] {
        filter(&mut window.app, text);
        assert!(!window.shows(NOTHING));
    }
    // Folded away is not the same as nothing.
    filter(&mut window.app, "sales");
    let shop = window.app.navigator_nodes()[0].clone();
    let _ = window.app.update(Message::Toggle(shop));
    assert!(!window.shows("orders") && !window.shows(NOTHING));
}

/// A fold that still runs when the text changes ends at once.
#[test]
fn a_change_of_the_text_ends_a_fold() {
    let (mut app, id) = opened();
    app.motion.enabled = true;
    let orders = database(id, "orders");
    let _ = app.update(Message::Toggle(orders.clone()));
    assert_eq!(app.folds.len(), 1);
    filter(&mut app, "sales");
    assert!(app.folds.is_empty());
    assert_eq!(app.folded(&orders), 1.0);
    // Folded by hand it does move, and that ends as well.
    let _ = app.update(Message::Toggle(orders.clone()));
    assert_eq!(app.folds.len(), 1);
    filter(&mut app, "");
    assert!(app.folds.is_empty());
    assert_eq!(app.folded(&orders), 0.0);
    let height = app.tree(300.0).height;
    let mut window = Window::new(app, SIZE);
    settle(&mut window);
    window.send(vec![Event::Window(iced_window::Event::RedrawRequested(
        window.now,
    ))]);
    assert_eq!(window.app.tree(300.0).height, height);
}

/// The rows that stay at the top are those of the filtered tree.
#[test]
fn the_rows_that_stay_are_there_with_a_filter() {
    let (mut window, _) = large(true);
    // Room for the count and all of the name.
    window.size.width = 1280.0;
    filter(&mut window.app, "table_01");
    settle(&mut window);
    wheel(&mut window, 100_000.0);
    settle(&mut window);
    wheel(&mut window, -600.0);
    settle(&mut window);
    assert!(window.app.nav_view.top > 600.0);
    let area = tree_area(&window);
    let at = |window: &mut Window, name: &str| {
        let seen = window.visible_all(name);
        seen.iter().any(|r| r.center_y() < area.y + 48.0)
    };
    assert!(at(&mut window, "db_20") && at(&mut window, "100 of 300"));
    window.click_at(iced::Point::new(100.0, area.y + 36.0));
    settle(&mut window);
    assert!(!window.shows(&table(150)));
    assert!(row_in_view(&mut window, "db_20"));
}
