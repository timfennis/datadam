//! Keyboard navigation between panes, in the grid and in the navigator,
//! driven through `App::update` with worker responses fed in directly.

use datadam::app::{Action, ActivePane, App, GridSelection, Message};
use datadam::worker::Response;
use datadam_core::domain::{Cell, ColumnMeta, ResultSet, ServerInfo};
use datadam_core::domain::{ConnId, ConnectionConfig, DriverKind};
use iced::keyboard::key::Named;
use iced_test::futures::futures::StreamExt;
use iced_test::futures::futures::executor::block_on;
use iced_test::runtime::Action as RuntimeAction;
use iced_test::runtime::task::into_stream;

fn app() -> App {
    App::new(datadam_core::testing::ports())
}

fn connected(app: &mut App) -> ConnId {
    let mut c = ConnectionConfig::new(DriverKind::MariaDb);
    c.name = "Shop".into();
    c.password = "secret".into();
    let id = c.id;
    app.config.upsert(c);
    let _ = app.update(Message::Worker(Response::Connected(
        id,
        Ok(ServerInfo {
            version: "11.4.5-MariaDB".into(),
            flavor: DriverKind::MariaDb,
        }),
    )));
    id
}

fn result(rows: usize) -> ResultSet {
    let col = |n: &str| ColumnMeta {
        name: n.into(),
        type_name: "INT".into(),
        origin: None,
    };
    ResultSet {
        columns: vec![col("a"), col("b")],
        rows: (0..rows)
            .map(|i| vec![Cell::Text(i.to_string()), Cell::Text("x".into())])
            .collect(),
        truncated: false,
        affected_rows: 0,
        last_insert_id: None,
        elapsed: std::time::Duration::ZERO,
    }
}

fn finish(app: &mut App, tab: u64, rs: ResultSet) {
    let _ = app.update(Message::Worker(Response::QueryDone {
        tab,
        sql: "SELECT 1".into(),
        result: Ok(vec![rs]),
        lost_session: false,
        in_transaction: None,
        session_database: None,
    }));
}

/// A connected app with a SQL tab showing `rows` rows of two columns.
fn sql_tab(rows: usize) -> (App, u64) {
    let mut app = app();
    let id = connected(&mut app);
    let _ = app.update(Message::Do(Action::OpenSql {
        conn: id,
        database: None,
        sql: String::new(),
    }));
    let tab = app.active_tab.unwrap();
    finish(&mut app, tab, result(rows));
    (app, tab)
}

fn key(app: &mut App, key: Named) {
    press(app, key, false);
}

/// Also when the app first asks whether the filter of the navigator has the
/// focus. Nothing has it here.
fn press(app: &mut App, key: Named, shift: bool) {
    let mut tasks = vec![app.update(Message::NavKey { key, shift })];
    while let Some(task) = tasks.pop() {
        let Some(mut actions) = into_stream(task) else {
            continue;
        };
        while let Some(action) = block_on(actions.next()) {
            match action {
                RuntimeAction::Output(message) => tasks.push(app.update(message)),
                RuntimeAction::Widget(operation) => drop(operation.finish()),
                _ => {}
            }
        }
    }
}

fn shift(app: &mut App, key: Named) {
    press(app, key, true);
}

fn selection(app: &App, tab: u64) -> Option<GridSelection> {
    app.tab(tab).unwrap().kind.query().unwrap().selection
}

#[test]
fn tab_cycles_navigator_editor_grid_in_a_sql_tab() {
    let (mut app, _) = sql_tab(3);
    assert_eq!(app.active_pane(), ActivePane::Navigator);
    key(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Editor);
    key(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Grid);
    key(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Navigator);
}

#[test]
fn shift_tab_goes_back() {
    let (mut app, _) = sql_tab(3);
    shift(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Grid);
    shift(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Editor);
}

#[test]
fn without_tabs_only_the_navigator() {
    let mut app = app();
    key(&mut app, Named::Tab);
    assert_eq!(app.active_pane(), ActivePane::Navigator);
    assert_eq!(app.pane_order(), vec![ActivePane::Navigator]);
}

#[test]
fn grid_without_rows_is_skipped() {
    let (app, _) = sql_tab(0);
    assert_eq!(
        app.pane_order(),
        vec![ActivePane::Navigator, ActivePane::Editor]
    );
}

#[test]
fn closing_the_tab_falls_back_to_the_navigator() {
    let (mut app, tab) = sql_tab(3);
    let _ = app.update(Message::PaneClicked(ActivePane::Grid));
    assert_eq!(app.active_pane(), ActivePane::Grid);
    let _ = app.update(Message::Do(Action::CloseTab(tab)));
    assert_eq!(app.active_pane(), ActivePane::Navigator);
}

#[test]
fn esc_keeps_the_selection_unless_the_grid_is_active() {
    let (mut app, tab) = sql_tab(3);
    let _ = app.update(Message::CellPress {
        tab,
        row: 1,
        col: 1,
    });
    let _ = app.update(Message::MouseReleased);
    let _ = app.update(Message::PaneClicked(ActivePane::Editor));
    let _ = app.update(Message::Escape);
    assert!(selection(&app, tab).is_some());
    let _ = app.update(Message::PaneClicked(ActivePane::Grid));
    let _ = app.update(Message::Escape);
    assert!(selection(&app, tab).is_none());
}

fn cell(app: &App, tab: u64) -> ((usize, usize), (usize, usize)) {
    let s = selection(app, tab).expect("a selection");
    (s.anchor, s.focus)
}

fn grid_active(app: &mut App) {
    let _ = app.update(Message::PaneClicked(ActivePane::Grid));
}

#[test]
fn first_arrow_selects_the_top_left_cell() {
    let (mut app, tab) = sql_tab(3);
    grid_active(&mut app);
    key(&mut app, Named::ArrowDown);
    assert_eq!(cell(&app, tab), ((0, 0), (0, 0)));
}

#[test]
fn arrows_move_the_cell_and_stop_at_the_edges() {
    let (mut app, tab) = sql_tab(3);
    grid_active(&mut app);
    key(&mut app, Named::ArrowRight);
    key(&mut app, Named::ArrowRight);
    assert_eq!(cell(&app, tab), ((0, 1), (0, 1)));
    key(&mut app, Named::ArrowRight);
    assert_eq!(cell(&app, tab), ((0, 1), (0, 1)));
    for _ in 0..5 {
        key(&mut app, Named::ArrowDown);
    }
    assert_eq!(cell(&app, tab), ((2, 1), (2, 1)));
    key(&mut app, Named::ArrowUp);
    assert_eq!(cell(&app, tab), ((1, 1), (1, 1)));
    for _ in 0..3 {
        key(&mut app, Named::ArrowLeft);
    }
    assert_eq!(cell(&app, tab), ((1, 0), (1, 0)));
}

#[test]
fn shift_arrow_extends_from_the_anchor() {
    let (mut app, tab) = sql_tab(3);
    grid_active(&mut app);
    key(&mut app, Named::ArrowDown);
    shift(&mut app, Named::ArrowDown);
    shift(&mut app, Named::ArrowRight);
    assert_eq!(cell(&app, tab), ((0, 0), (1, 1)));
}

#[test]
fn arrow_after_a_new_result_starts_again() {
    let (mut app, tab) = sql_tab(3);
    grid_active(&mut app);
    let _ = app.update(Message::CellPress {
        tab,
        row: 2,
        col: 1,
    });
    let _ = app.update(Message::MouseReleased);
    finish(&mut app, tab, result(3));
    key(&mut app, Named::ArrowDown);
    assert_eq!(cell(&app, tab), ((0, 0), (0, 0)));
}

#[test]
fn arrows_do_nothing_when_the_navigator_is_active() {
    let (mut app, tab) = sql_tab(3);
    key(&mut app, Named::ArrowDown);
    assert!(selection(&app, tab).is_none());
}

fn set_scroll(app: &mut App, tab: u64, height: f32) {
    let t = app.tabs.iter_mut().find(|t| t.id == tab).unwrap();
    if let datadam::app::TabKind::Sql(s) = &mut t.kind {
        s.query.scroll.height = height;
        s.query.scroll.width = 400.0;
    }
}

#[test]
fn moving_below_the_viewport_scrolls() {
    let (mut app, tab) = sql_tab(3);
    set_scroll(&mut app, tab, 48.0);
    grid_active(&mut app);
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::ArrowDown);
    key(&mut app, Named::ArrowDown);
    let q = app.tab(tab).unwrap().kind.query().unwrap();
    // Row 2 ends at 3 × 24 = 72; the 48 px viewport then starts at 24.
    assert_eq!(q.scroll.y, 24.0);
    key(&mut app, Named::ArrowUp);
    key(&mut app, Named::ArrowUp);
    let q = app.tab(tab).unwrap().kind.query().unwrap();
    assert_eq!(q.scroll.y, 0.0);
}

use datadam::app::Node;
use datadam_core::domain::{TableInfo, TableKind};

fn table(name: &str) -> TableInfo {
    TableInfo {
        name: name.into(),
        kind: TableKind::Table,
        engine: None,
        rows_estimate: None,
        comment: String::new(),
    }
}

/// Connection "Shop" expanded with databases a and b; a expanded with t1, t2.
fn tree() -> (App, ConnId) {
    let mut app = app();
    let id = connected(&mut app);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    let _ = app.update(Message::Worker(Response::Databases(
        id,
        Ok(vec!["a".into(), "b".into()]),
    )));
    let _ = app.update(Message::Toggle(Node::Db(id, "a".into())));
    let _ = app.update(Message::Worker(Response::Tables(
        id,
        "a".into(),
        Ok(vec![table("t1"), table("t2")]),
    )));
    (app, id)
}

fn db(id: ConnId, name: &str) -> Node {
    Node::Db(id, name.into())
}

fn tbl(id: ConnId, name: &str) -> Node {
    Node::Table(id, "a".into(), name.into())
}

#[test]
fn navigator_nodes_follow_the_tree() {
    let (app, id) = tree();
    assert_eq!(
        app.navigator_nodes(),
        vec![
            Node::Conn(id),
            db(id, "a"),
            tbl(id, "t1"),
            tbl(id, "t2"),
            db(id, "b"),
        ]
    );
}

#[test]
fn down_and_up_move_the_selection() {
    let (mut app, id) = tree();
    app.selected = None;
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.selected, Some(Node::Conn(id)));
    key(&mut app, Named::ArrowDown);
    assert_eq!(app.selected, Some(db(id, "a")));
    key(&mut app, Named::ArrowUp);
    assert_eq!(app.selected, Some(Node::Conn(id)));
    key(&mut app, Named::ArrowUp);
    assert_eq!(app.selected, Some(Node::Conn(id)));
}

#[test]
fn right_expands_then_enters_left_collapses_then_leaves() {
    let (mut app, id) = tree();
    app.selected = Some(db(id, "b"));
    key(&mut app, Named::ArrowRight);
    assert!(app.expanded.contains(&db(id, "b")));

    app.selected = Some(db(id, "a"));
    key(&mut app, Named::ArrowRight);
    assert_eq!(app.selected, Some(tbl(id, "t1")));
    key(&mut app, Named::ArrowLeft);
    assert_eq!(app.selected, Some(db(id, "a")));
    key(&mut app, Named::ArrowLeft);
    assert!(!app.expanded.contains(&db(id, "a")));
    assert_eq!(app.selected, Some(db(id, "a")));
}

#[test]
fn enter_on_a_table_opens_its_data() {
    let (mut app, id) = tree();
    app.selected = Some(tbl(id, "t1"));
    key(&mut app, Named::Enter);
    let tab = app.tab(app.active_tab.expect("a tab")).unwrap();
    assert!(matches!(&tab.kind, datadam::app::TabKind::Data(d) if d.table == "t1"));
    assert_eq!(app.active_pane(), ActivePane::Navigator);
}

#[test]
fn enter_on_a_database_toggles_it() {
    let (mut app, id) = tree();
    app.selected = Some(db(id, "a"));
    key(&mut app, Named::Enter);
    assert!(!app.expanded.contains(&db(id, "a")));
    key(&mut app, Named::Enter);
    assert!(app.expanded.contains(&db(id, "a")));
}

#[test]
fn a_connecting_connection_has_no_child_nodes() {
    let mut app = app();
    let mut c = ConnectionConfig::new(DriverKind::MariaDb);
    c.password = "secret".into();
    let id = c.id;
    app.config.upsert(c);
    let _ = app.update(Message::Toggle(Node::Conn(id)));
    assert_eq!(app.navigator_nodes(), vec![Node::Conn(id)]);
}

/// Through the real view: with a SQL tab on screen and nothing focused, Tab
/// is not used by any widget (so the app moves the pane) and the SQL stays.
#[test]
fn tab_reaches_the_app_while_the_sql_editor_has_no_focus() {
    let (app, _) = sql_tab(3);
    let mut ui = iced_test::Simulator::with_size(
        datadam::ui::style::settings(),
        (1280.0, 800.0),
        app.view(),
    );
    let status = ui.tap_key(Named::Tab);
    assert_eq!(status, iced::event::Status::Ignored);
    let sent: Vec<Message> = ui.into_messages().collect();
    assert!(
        !sent.iter().any(|m| matches!(m, Message::Editor(..))),
        "{sent:?}"
    );
}

/// Scrolling the header row (with the mouse over it) moves the grid along.
#[test]
fn scrolling_the_header_scrolls_the_grid() {
    let (mut app, tab) = sql_tab(3);
    let _ = app.update(Message::GridHeaderScrolled(tab, 120.0));
    let q = app.tab(tab).unwrap().kind.query().unwrap();
    assert_eq!(q.scroll.x, 120.0);
}

/// The header row reports a scroll instead of moving on its own.
#[test]
fn the_header_row_reports_its_scroll() {
    let (mut app, tab) = sql_tab(3);
    // Wider than the window, so there is something to scroll.
    let mut wide = result(1);
    wide.columns = (0..40)
        .map(|i| ColumnMeta {
            name: format!("column_{i}"),
            type_name: "INT".into(),
            origin: None,
        })
        .collect();
    wide.rows = vec![(0..40).map(|_| Cell::Text("x".into())).collect()];
    finish(&mut app, tab, wide);
    let mut ui = iced_test::Simulator::with_size(
        datadam::ui::style::settings(),
        (1280.0, 800.0),
        app.view(),
    );
    let header = ui.find("column_3").expect("the column header").bounds();
    ui.point_at(header.center());
    let _ = ui.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
        delta: iced::mouse::ScrollDelta::Pixels { x: -40.0, y: 0.0 },
    })]);
    let sent: Vec<Message> = ui.into_messages().collect();
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::GridHeaderScrolled(t, _) if *t == tab)),
        "{sent:?}"
    );
}
