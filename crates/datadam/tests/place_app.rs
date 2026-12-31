//! Which connection, database and server a tab or a window is on, as it is on
//! the screen.

mod window;

use std::sync::Arc;
use std::time::Instant;

use datadam::app::{Action, App, Message, PendingRun};
use datadam::ui::connection_dialog::DialogMessage;
use datadam::ui::row_editor::RowEditorMessage;
use datadam::worker::Response;
use datadam_core::domain::ConnectionMode::{self, Cautious, Normal, ReadOnly};
use datadam_core::domain::DriverKind::{self, MariaDb, MySql, Postgres};
use datadam_core::domain::{
    Cell, ColumnInfo, ColumnMeta, ConnId, ConnectionConfig, IndexInfo, ResultSet, RowEdit,
    TableStructure,
};
use datadam_core::error::DbError;
use datadam_core::ports::Ports;
use datadam_core::testing::{FakeConnector, FakeDatabase};
use iced::{Event, Rectangle, Size, Theme, mouse};
use window::Window;

const SIZE: (f32, f32) = (1280.0, 800.0);
const SMALLEST: (f32, f32) = (800.0, 500.0);
const MODES: [ConnectionMode; 3] = [Normal, Cautious, ReadOnly];

fn app() -> App {
    let mut app = App::new(datadam_core::testing::ports());
    app.motion.enabled = false;
    app
}

fn config(driver: DriverKind, name: &str, mode: ConnectionMode) -> ConnectionConfig {
    let mut config = ConnectionConfig::new(driver);
    config.name = name.into();
    config.password = "secret".into();
    config.host = "db.example.com".into();
    config.mode = mode;
    if driver == Postgres {
        config.database = Some("shop".into());
    }
    config
}

fn add(app: &mut App, config: ConnectionConfig) -> ConnId {
    let id = config.id;
    app.config.upsert(config);
    id
}

fn with(driver: DriverKind, name: &str, mode: ConnectionMode) -> (App, ConnId) {
    let mut app = app();
    let id = add(&mut app, config(driver, name, mode));
    (app, id)
}

fn open(app: &mut App, action: Action) -> u64 {
    let _ = app.update(Message::Do(action));
    app.active_tab.expect("a tab")
}

fn open_sql(app: &mut App, conn: ConnId, database: Option<&str>, sql: &str) -> u64 {
    let (database, sql) = (database.map(str::to_string), sql.to_string());
    open(
        app,
        Action::OpenSql {
            conn,
            database,
            sql,
        },
    )
}

fn answer(app: &mut App, tab: u64, result: Result<Vec<ResultSet>, String>) {
    let _ = app.update(Message::Worker(Response::QueryDone {
        tab,
        sql: "SELECT 1".into(),
        result: result.map_err(DbError::Other),
        lost_session: false,
        in_transaction: None,
        session_database: None,
    }));
}

/// A tab with the row `id = 12` of a table with this many columns.
fn open_rows(app: &mut App, conn: ConnId, database: &str, table: &str, columns: usize) -> u64 {
    let (database, table) = (database.to_string(), table.to_string());
    let tab = open(
        app,
        Action::OpenData {
            conn,
            database,
            table,
        },
    );
    let name = |i| match i {
        0 => "id".to_string(),
        i => format!("column_{i}"),
    };
    let info = |i| ColumnInfo {
        name: name(i),
        column_type: "int".into(),
        nullable: false,
        key: if i == 0 { "PRI".into() } else { String::new() },
        default: None,
        extra: String::new(),
        comment: String::new(),
    };
    let meta = |i| ColumnMeta {
        name: name(i),
        type_name: "INT".into(),
        origin: None,
    };
    let structure = TableStructure {
        columns: (0..columns).map(info).collect(),
        indexes: vec![IndexInfo {
            name: "PRIMARY".into(),
            unique: true,
            primary: true,
            columns: vec!["id".into()],
            index_type: "BTREE".into(),
        }],
        ddl: String::new(),
    };
    let _ = app.update(Message::Worker(Response::Structure(tab, Ok(structure))));
    let rows = ResultSet {
        columns: (0..columns).map(meta).collect(),
        rows: vec![vec![Cell::Text("12".into()); columns]],
        ..ResultSet::default()
    };
    answer(app, tab, Ok(vec![rows]));
    assert_eq!(
        app.rows_editable(tab).is_ok(),
        app.mode(conn) != ReadOnly,
        "{:?}",
        app.rows_editable(tab)
    );
    tab
}

fn open_structure(app: &mut App, conn: ConnId, database: &str, table: &str) -> u64 {
    let (database, table) = (database.to_string(), table.to_string());
    let action = Action::OpenStructure {
        conn,
        database,
        table,
    };
    open(app, action)
}

/// The texts on the screen, in order, and the app again.
fn texts(app: App, size: (f32, f32)) -> (App, Vec<String>) {
    let window = Window::new(app, size);
    let texts = window.texts();
    (window.app, texts)
}

/// Whether these texts are on the screen directly after each other.
fn has(texts: &[String], wanted: &[&str]) -> bool {
    texts.windows(wanted.len()).any(|part| part == wanted)
}

/// What is drawn in the window on top, which starts with this title.
fn below<'a>(texts: &'a [String], title: &str) -> &'a [String] {
    // Not a button with the same text, which has another one after it.
    let button = |i: usize| ["Cancel", "Back"].contains(&texts[i + 1].as_str());
    let start = (0..texts.len() - 1)
        .rev()
        .find(|i| texts[*i].starts_with(title) && !button(*i));
    &texts[start.unwrap_or_else(|| panic!("no {title} in {texts:?}"))..]
}

fn mode_text(mode: ConnectionMode) -> Option<&'static str> {
    match mode {
        Normal => None,
        Cautious => Some("⚠ Cautious"),
        ReadOnly => Some("🔒 Read only"),
    }
}

#[test]
fn every_kind_of_tab_has_the_bar() {
    for mode in MODES {
        for driver in DriverKind::ALL {
            let (mut app, conn) = with(driver, "Bob-db", mode);
            let (icon, server, schema, table, chosen) = match driver {
                MySql => ("[MySql]", "3306", "shop", "› shop › klant", "› shop"),
                MariaDb => ("[MariaDb]", "3306", "shop", "› shop › klant", "› shop"),
                Postgres => (
                    "[Postgres]",
                    "5432",
                    "public",
                    "› shop › public › klant",
                    "› shop › public",
                ),
            };
            let server = format!("db.example.com:{server}");
            for (kind, path) in [
                ("data", table),
                ("relations", table),
                ("structure", table),
                ("sql", chosen),
            ] {
                match kind {
                    "data" => open_rows(&mut app, conn, schema, "klant", 2),
                    "relations" => {
                        let data = app.active_tab.unwrap();
                        let tab = open(&mut app, Action::ShowRelations(data, 0));
                        assert_ne!(tab, data);
                        tab
                    }
                    "structure" => open_structure(&mut app, conn, schema, "klant"),
                    _ => open_sql(&mut app, conn, Some(schema), ""),
                };
                let shown;
                (app, shown) = texts(app, SIZE);
                let mut bar = vec![icon, "Bob-db", path, &server];
                bar.extend(mode_text(mode));
                assert!(has(&shown, &bar), "{kind}: {bar:?} in {shown:?}");
                // The mode is there once, and no other.
                for text in MODES.into_iter().filter_map(mode_text) {
                    let count = shown.iter().filter(|t| *t == text).count();
                    let wanted = usize::from(mode_text(mode) == Some(text));
                    assert_eq!(count, wanted, "{kind}: {text}");
                }
            }
        }
    }
}

#[test]
fn postgres_without_a_database_shows_that_of_the_user() {
    let mut app = app();
    let mut connection = config(Postgres, "Bob-db", Normal);
    connection.database = None;
    connection.user = "bob".into();
    let conn = add(&mut app, connection);
    open_sql(&mut app, conn, None, "");
    let (_, shown) = texts(app, SIZE);
    assert!(has(&shown, &["[Postgres]", "Bob-db", "› bob"]), "{shown:?}");
}

#[test]
fn a_tab_has_the_icon_the_title_the_name_and_the_mark() {
    for (mode, mark) in [
        (Normal, None),
        (Cautious, Some("⚠")),
        (ReadOnly, Some("🔒")),
    ] {
        let (mut app, conn) = with(Postgres, "Bob-db", mode);
        open_rows(&mut app, conn, "public", "klant", 2);
        let (_, shown) = texts(app, SIZE);
        let mut tab = vec!["[Postgres]", "public.klant", "· Bob-db"];
        tab.extend(mark);
        tab.push("✕");
        assert!(has(&shown, &tab), "{tab:?} in {shown:?}");
    }
}

#[test]
fn the_same_table_on_two_connections_differs() {
    let (mut app, test) = with(Postgres, "Test", Normal);
    let production = add(&mut app, config(Postgres, "Production", Normal));
    for conn in [test, production] {
        open_rows(&mut app, conn, "public", "klant", 2);
    }
    let (_, shown) = texts(app, SIZE);
    for name in ["· Test", "· Production"] {
        assert!(has(&shown, &["public.klant", name]), "{shown:?}");
    }
    // The bar is that of the tab in front.
    let bar = ["Production", "› shop › public › klant"];
    assert!(has(&shown, &bar), "{shown:?}");
    assert!(!has(&shown, &["Test", "› shop › public › klant"]));
}

#[test]
fn an_sql_tab_has_the_name_once() {
    let (mut app, conn) = with(MySql, "Bob-db", Normal);
    open_sql(&mut app, conn, Some("shop"), "");
    let (_, shown) = texts(app, SIZE);
    assert!(
        has(&shown, &["[MySql]", "SQL", "· Bob-db", "✕"]),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|t| t.contains("SQL: ")), "{shown:?}");
}

#[test]
fn a_chosen_database_is_in_the_bar_at_once() {
    let (mut app, conn) = with(MySql, "Bob-db", Normal);
    let tab = open_sql(&mut app, conn, Some("shop"), "");
    let choice = datadam::app::DbChoice(Some("archive".into()));
    let _ = app.update(Message::SetDatabase(tab, choice));
    let (_, shown) = texts(app, SIZE);
    assert!(has(&shown, &["Bob-db", "› archive"]), "{shown:?}");
}

fn delete_row(app: &mut App, tab: u64) {
    let _ = app.update(Message::Do(Action::DeleteRow(tab, 0)));
    assert!(app.confirm_delete.is_some());
}

fn run(app: &mut App, tab: u64) {
    let _ = app.update(Message::Run { tab, script: true });
    assert!(app.confirm_run.is_some());
}

/// Two connections that differ in nothing but the PostgreSQL database.
#[test]
fn two_databases_on_one_server_differ() {
    for name in ["Bob-db", ""] {
        let shown = ["shop", "archive"].map(|database| {
            let mut app = app();
            let mut connection = config(Postgres, name, Normal);
            connection.database = Some(database.into());
            let conn = add(&mut app, connection);
            let tab = open_rows(&mut app, conn, "public", "klant", 2);
            let bar;
            (app, bar) = texts(app, SIZE);
            let path = format!("› {database} › public › klant");
            assert!(bar.contains(&path), "{bar:?}");

            delete_row(&mut app, tab);
            let delete;
            (app, delete) = texts(app, SIZE);
            let delete = below(&delete, "Delete row?").to_vec();
            let _ = app.update(Message::CancelDelete);

            let _ = app.update(Message::Do(Action::AddRow(tab)));
            let edit;
            (app, edit) = texts(app, SIZE);
            let edit = below(&edit, "Add row").to_vec();
            app.row_editor = None;

            let tab = open_sql(&mut app, conn, None, "DELETE FROM t");
            run(&mut app, tab);
            let run = texts(app, SIZE).1;
            let run = below(&run, "Change every row?").to_vec();
            [delete, edit, run]
        });
        for (shop, archive) in shown[0].iter().zip(&shown[1]) {
            let has = |texts: &[String], name: &str| texts.iter().any(|t| t.contains(name));
            assert!(has(shop, "shop") && !has(shop, "archive"), "{shop:?}");
            assert!(has(archive, "archive"), "{archive:?}");
        }
    }
}

#[test]
fn without_a_name_the_server_is_not_repeated() {
    let (mut app, conn) = with(MySql, "", Normal);
    let tab = open_rows(&mut app, conn, "shop", "klant", 2);
    delete_row(&mut app, tab);
    let (_, shown) = texts(app, SIZE);
    let name = "root@db.example.com:3306";
    assert!(
        has(&shown, &["[MySql]", name, "› shop › klant"]),
        "{shown:?}"
    );
    assert!(!shown.iter().any(|t| t == "db.example.com:3306"));
    let question = below(&shown, "Delete row?").join(" ");
    assert_eq!(question.matches("db.example.com").count(), 1, "{question}");
}

/// Also with its tabs and a window open.
#[tokio::test]
async fn a_changed_connection_shows_at_once() {
    let (mut app, conn) = with(MySql, "Bob-db", Normal);
    open_rows(&mut app, conn, "shop", "klant", 2);
    open_sql(&mut app, conn, None, "");
    let _ = app.update(Message::Do(Action::EditConnection(conn)));
    for change in [
        DialogMessage::Name("Production".into()),
        DialogMessage::Mode(Cautious),
        DialogMessage::Save,
    ] {
        let _ = app.update(Message::Dialog(change));
    }
    assert!(app.dialog.is_none());
    let (_, shown) = texts(app, SIZE);
    let server = "db.example.com:3306";
    assert!(
        has(
            &shown,
            &[
                "[MySql]",
                "Production",
                "› no database",
                server,
                "⚠ Cautious"
            ]
        ),
        "{shown:?}"
    );
    assert!(has(&shown, &["shop.klant", "· Production", "⚠"]));
    assert!(has(&shown, &["SQL", "· Production", "⚠"]));
    let tabs = shown.iter().filter(|t| t.contains("Bob-db")).count();
    let logged = shown.iter().filter(|t| t.contains("Connection")).count();
    assert!(tabs <= logged, "{shown:?}");
}

/// Opens a transaction in a new SQL tab.
fn transaction(app: &mut App, conn: ConnId) -> u64 {
    let sql = "UPDATE t SET a = 1 WHERE id = 1";
    let tab = open_sql(app, conn, None, sql);
    let _ = app.update(Message::Run { tab, script: true });
    if app.confirm_run.is_some() {
        let _ = app.update(Message::ConfirmRun);
    }
    let _ = app.update(Message::Worker(Response::QueryDone {
        tab,
        sql: sql.into(),
        result: Ok(vec![]),
        lost_session: false,
        in_transaction: Some(true),
        session_database: None,
    }));
    tab
}

#[test]
fn log_messages_and_questions_name_the_connection() {
    let (mut app, test) = with(MySql, "Test", Normal);
    let production = add(&mut app, config(Postgres, "Production", Cautious));
    let tab = transaction(&mut app, test);
    transaction(&mut app, production);
    let toast = |app: &App, title: &str| app.toasts.iter().any(|t| t.title == title);
    assert!(toast(&app, "Done: SQL · Test"));
    assert!(toast(&app, "Done: SQL · Production"));

    // Quitting rolls back those of both.
    let _ = app.update(Message::CloseRequested);
    let shown;
    (app, shown) = texts(app, SIZE);
    let question = below(&shown, "Quit Datadam?");
    for line in ["SQL · Test · 1 statement", "SQL · Production · 1 statement"] {
        assert!(question.iter().any(|t| t == line), "{question:?}");
    }
    let _ = app.update(Message::CancelDiscard);

    // The present name counts, not the one the tab was opened with.
    let mut renamed = app.config.get(test).unwrap().clone();
    renamed.name = "Staging".into();
    app.config.upsert(renamed);
    let ended = |commit, result| Response::TransactionEnded {
        tab,
        commit,
        result,
        in_transaction: Some(true),
        lost_session: false,
    };
    let _ = app.update(Message::EndTransaction { tab, commit: true });
    let _ = app.update(Message::Worker(ended(true, Err("deadlock".into()))));
    let line = "[SQL · Staging] Commit failed: deadlock";
    assert!(app.log.iter().any(|l| l.contains(line)), "{:?}", app.log);
    let _ = app.update(Message::EndTransaction { tab, commit: false });
    let _ = app.update(Message::Worker(ended(false, Ok(()))));
    let last = app.toasts.last().unwrap();
    assert_eq!(
        (last.title.as_str(), last.body.as_str()),
        ("Rolled back", "SQL · Staging")
    );

    let rows = open_rows(&mut app, production, "public", "klant", 2);
    answer(&mut app, rows, Err("no such table".into()));
    let line = "[public.klant · Production] Error: no such table";
    assert!(app.log.iter().any(|l| l.contains(line)), "{:?}", app.log);
    let structure = open_structure(&mut app, production, "public", "klant");
    let failed = Response::Structure(structure, Err("gone".into()));
    let _ = app.update(Message::Worker(failed));
    assert!(toast(&app, "Loading ⚙ public.klant · Production failed"));
}

#[test]
fn every_window_names_the_connection() {
    for mode in [Normal, Cautious] {
        for (driver, server) in [
            (MySql, "db.example.com:3306"),
            (Postgres, "shop on db.example.com:5432"),
        ] {
            let schema = if driver == Postgres { "public" } else { "shop" };
            let table = format!("{schema}.klant");
            let check = |app: App, title: &str| {
                let (app, shown) = texts(app, SIZE);
                let window = below(&shown, title);
                assert!(window.iter().any(|t| t == "Bob-db"), "{window:?}");
                let all = window.join(" ");
                assert!(!all.contains("Other"), "{mode:?}: {all}");
                assert_eq!(all.matches("Bob-db").count(), 1, "{mode:?}: {all}");
                assert_eq!(all.matches(server).count(), 1, "{mode:?}: {all}");
                (app, all)
            };
            // The same table on a connection before it, in the other mode.
            let other_mode = if mode == Normal { Cautious } else { Normal };
            let (mut app, other) = with(driver, "Other", other_mode);
            open_rows(&mut app, other, schema, "klant", 2);
            let conn = add(&mut app, config(driver, "Bob-db", mode));
            let tab = open_rows(&mut app, conn, schema, "klant", 2);

            let mut all;
            for (action, title) in [
                (Action::AddRow(tab), "Add row"),
                (Action::DuplicateRow(tab, 0), "Duplicate row"),
                (Action::EditRow(tab, 0), "Edit row"),
            ] {
                let _ = app.update(Message::Do(action));
                let row = Ok(vec![Cell::Text("12".into()); 2]);
                let _ = app.update(Message::Worker(Response::RowFetched(tab, row)));
                (app, all) = check(app, title);
                assert!(all.contains(&table), "{all}");
                let value = RowEditorMessage::Line(1, "13".into());
                let _ = app.update(Message::RowEditor(value));
                if mode == Cautious {
                    // The question before saving is in the same window.
                    let _ = app.update(Message::RowEditor(RowEditorMessage::Save));
                    (app, all) = check(app, title);
                    assert!(all.contains("⚠ You are about to change data."), "{all}");
                }
                app.row_editor = None;
            }

            delete_row(&mut app, tab);
            (app, all) = check(app, "Delete row?");
            let sentence =
                format!("Row id = 12 will be deleted from {table} on Bob-db ({server}).");
            assert!(all.contains(&sentence), "{all}");
            assert_eq!(all.contains("⚠ This changes data."), mode == Cautious);
            let _ = app.update(Message::CancelDelete);

            for (sql, title, asks) in [
                ("DELETE FROM t", "Change every row?", true),
                (
                    "DELETE FROM t WHERE id = 1",
                    "Change data?",
                    mode == Cautious,
                ),
            ] {
                if asks {
                    let tab = open_sql(&mut app, conn, None, sql);
                    run(&mut app, tab);
                    (app, all) = check(app, title);
                    let note = all.contains("⚠ You are about to change data.");
                    assert_eq!(note, mode == Cautious, "{all}");
                    let _ = app.update(Message::CancelRun);
                }
            }
        }
    }
}

/// It says why the buttons are gone, so it has to be readable.
#[test]
fn the_reason_why_old_rows_cannot_be_changed_is_in_view() {
    for size in [SIZE, SMALLEST] {
        for name in ["Bob-db".to_string()].into_iter().chain(long_names()) {
            let (mut app, conn) = with(MySql, &name, Normal);
            let tab = open_rows(&mut app, conn, "shop", "klant", 2);
            let _ = app.update(Message::Do(Action::EditConnection(conn)));
            for change in [
                DialogMessage::Host("production.example.com".into()),
                DialogMessage::Save,
            ] {
                let _ = app.update(Message::Dialog(change));
            }
            assert!(app.rows_editable(tab).is_err());
            // Without the message that it was saved.
            app.toasts.clear();
            let mut window = Window::new(app, size);
            let texts = window.texts();
            let start = "Loaded before the settings of ";
            let reason = texts.iter().find(|t| t.starts_with(start));
            let reason = reason.expect("the reason").clone();
            assert!(reason.ends_with(" changed; refresh first"), "{reason}");
            inside(&mut window, &reason, Rectangle::with_size(Size::from(size)));
            let seen = window.visible(&reason).unwrap();
            let needed = width_of(&reason);
            assert!(seen.width >= needed - 1.0, "{size:?}: {seen:?}, {needed}");
            // In the smallest window the filters leave no room for the button;
            // Enter in one of them refreshes too.
            if size == SIZE {
                inside(&mut window, "⟳ Refresh", Rectangle::with_size(size.into()));
            }
        }
    }
}

/// How wide a small text is when it has all the room.
fn width_of(content: &str) -> f32 {
    use iced::advanced::text::Paragraph as _;
    use iced::advanced::{graphics::text::Paragraph, text};
    let paragraph = Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: datadam::ui::style::size::SMALL.into(),
        line_height: text::LineHeight::default(),
        font: datadam::ui::style::SANS,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    });
    paragraph.min_width()
}

/// What is said about a row that was changed names the connection, also when
/// another tab is in front or its own tab is gone.
#[tokio::test]
async fn a_changed_row_is_told_with_the_connection() {
    let key = || datadam_core::domain::RowKey(vec![("id".into(), "12".into())]);
    let (database, table) = (|| "public".to_string(), || "klant".to_string());
    let edits = [
        (
            RowEdit::Insert {
                database: database(),
                table: table(),
                values: vec![],
            },
            "Added a row",
        ),
        (
            RowEdit::Update {
                database: database(),
                table: table(),
                key: key(),
                set: vec![],
            },
            "Updated row id = 12",
        ),
        (
            RowEdit::Delete {
                database: database(),
                table: table(),
                key: key(),
            },
            "Deleted row id = 12",
        ),
    ];
    let (mut app, test) = with(Postgres, "Test", Normal);
    let production = add(&mut app, config(Postgres, "Production", Normal));
    let on_test = open_rows(&mut app, test, "public", "klant", 2);
    let tab = open_rows(&mut app, production, "public", "klant", 2);
    let _ = app.update(Message::Do(Action::ActivateTab(on_test)));
    for closed in [false, true] {
        if closed {
            let _ = app.update(Message::Do(Action::CloseTab(tab)));
        }
        for (edit, what) in &edits {
            let done = |result| {
                Message::Worker(Response::EditDone {
                    conn: production,
                    tab,
                    edit: edit.clone(),
                    result,
                })
            };
            let _ = app.update(done(Ok(1)));
            let toast = app.toasts.last().unwrap();
            let said = format!("public.klant · Production: {what}");
            assert_eq!((&*toast.title, &toast.body), ("Saved", &said));
            let logged = format!("[public.klant · Production] {what}");
            assert!(app.log.iter().any(|l| l.contains(&logged)), "{:?}", app.log);

            let _ = app.update(done(Err(DbError::Other("no rights".into()))));
            let toast = app.toasts.last().unwrap();
            let title = match edit {
                RowEdit::Delete { .. } => "Delete failed",
                _ => "Saving failed",
            };
            let said = "public.klant · Production: no rights";
            assert_eq!((&*toast.title, &*toast.body), (title, said));
            let logged = format!("[public.klant · Production] {title}: no rights");
            assert!(app.log.iter().any(|l| l.contains(&logged)), "{:?}", app.log);
        }
    }
}

/// Everything that is said about a transaction, with one open on two
/// connections.
#[test]
fn every_message_about_a_transaction_names_the_connection() {
    type Answer = fn(u64) -> Response;
    fn run(tab: u64, sql: &str, ok: bool, lost: bool, open: Option<bool>) -> Response {
        Response::QueryDone {
            tab,
            sql: sql.into(),
            result: if ok {
                Ok(vec![])
            } else {
                Err(DbError::Query("gone".into()))
            },
            lost_session: lost,
            in_transaction: open,
            session_database: None,
        }
    }
    fn end(tab: u64, commit: bool, open: Option<bool>) -> Response {
        Response::TransactionEnded {
            tab,
            commit,
            result: Err("gone".into()),
            in_transaction: open,
            lost_session: false,
        }
    }
    let cases: [(&str, Answer); 7] = [
        ("Commit failed", |t| end(t, true, Some(true))),
        ("Commit failed", |t| end(t, true, Some(false))),
        ("Rollback failed", |t| end(t, false, Some(true))),
        ("Transaction rolled back", |t| {
            run(t, "SELECT 1", false, true, None)
        }),
        ("Transaction committed", |t| {
            run(t, "ALTER TABLE t ADD b INT", true, false, Some(false))
        }),
        ("Transaction rolled back", |t| {
            run(
                t,
                "UPDATE t SET a = 2 WHERE id = 1",
                false,
                false,
                Some(false),
            )
        }),
        ("Transaction ended", |t| {
            run(t, "SET autocommit = 1", true, false, Some(false))
        }),
    ];
    for (i, (title, answer)) in cases.into_iter().enumerate() {
        let (mut app, test) = with(MySql, "Test", Normal);
        let production = add(&mut app, config(MySql, "Production", Normal));
        transaction(&mut app, test);
        let tab = transaction(&mut app, production);
        app.toasts.clear();
        app.log.clear();
        let _ = app.update(Message::Worker(answer(tab)));
        let told: Vec<_> = app.toasts.iter().map(|t| (&*t.title, &*t.body)).collect();
        let toast = told.iter().find(|(t, _)| *t == title);
        let (_, body) = toast.unwrap_or_else(|| panic!("{i}: no {title} in {told:?}"));
        assert!(body.starts_with("SQL · Production: "), "{i}: {body}");
        assert!(body.len() > 20, "{i}: it says why: {body}");
        let first = app.log.first().expect("a line in the log");
        assert!(first.contains("[SQL · Production] "), "{i}: {first}");
        assert!(!app.log.iter().any(|l| l.contains("Test")), "{i}");
    }
}

/// Two databases on one server that differ in nothing else.
#[test]
fn without_a_name_the_label_has_the_postgres_database() {
    let mut app = app();
    for database in ["shop", "archive"] {
        let mut connection = config(Postgres, "", Normal);
        connection.database = Some(database.into());
        connection.user = "bob".into();
        let conn = add(&mut app, connection);
        transaction(&mut app, conn);
    }
    let conn = add(&mut app, config(MySql, "", Normal));
    transaction(&mut app, conn);
    let _ = app.update(Message::CloseRequested);
    let (app, shown) = texts(app, SIZE);
    let question = below(&shown, "Quit Datadam?");
    for label in [
        "SQL · bob@db.example.com:5432 (shop)",
        "SQL · bob@db.example.com:5432 (archive)",
        "SQL · root@db.example.com:3306",
    ] {
        let line = format!("{label} · 1 statement");
        assert!(question.contains(&line), "{line} in {question:?}");
        let logged = format!("[{label}] ");
        assert!(app.log.iter().any(|l| l.contains(&logged)), "{:?}", app.log);
    }
}

/// "Change data?" and "Change every row?" have the database that the bar has.
#[test]
fn the_questions_before_a_run_name_the_database() {
    for (driver, chosen, words) in [
        (MySql, Some("shop_test"), "Database shop_test on Bob-db"),
        (MySql, Some("shop"), "Database shop on Bob-db"),
        (MariaDb, None, "No database on Bob-db"),
        (Postgres, Some("crm"), "Schema crm on Bob-db (shop on "),
        (Postgres, None, "On Bob-db (shop on "),
    ] {
        for (sql, title) in [
            ("DELETE FROM t", "Change every row?"),
            ("DELETE FROM t WHERE id = 1", "Change data?"),
        ] {
            let (mut app, conn) = with(driver, "Bob-db", Cautious);
            let tab = open_sql(&mut app, conn, chosen, sql);
            run(&mut app, tab);
            let (_, shown) = texts(app, SIZE);
            let question = below(&shown, title).join(" ");
            let words = format!("{title} {words}");
            assert!(question.starts_with(&words), "{words}: {question}");
        }
    }
}

/// With nothing chosen: where the session is, or that nobody knows.
#[tokio::test]
async fn the_question_before_a_run_says_where_the_session_is() {
    let mut live = Live::new(MySql, Some("shop")).await;
    let unknown = Err(DbError::Query("question failed".into()));
    for (sql, then_in, words) in [
        ("SELECT 1", Ok(Some("shop")), "Database shop on Bob-db"),
        ("USE crm", Ok(Some("crm")), "Database crm on Bob-db"),
        ("SELECT 1", Ok(None), "No database on Bob-db"),
        ("SELECT 1", unknown, "Database unknown on Bob-db"),
    ] {
        live.run(sql, then_in).await;
        live.type_sql("DELETE FROM t").await;
        let run = Message::Run {
            tab: live.tab,
            script: true,
        };
        live.window.update(run).await;
        let texts = live.window.texts();
        let question = below(&texts, "Change every row?").join(" ");
        assert!(question.contains(words), "{words}: {question}");
        live.window.update(Message::CancelRun).await;
    }
}

/// The navigator dragged as far as the mouse goes, in the smallest window.
#[test]
fn a_narrow_pane_keeps_the_mode_and_the_name() {
    use iced::widget::pane_grid::{Node, ResizeEvent};
    for name in ["Bob-db", "Production of the shop in Amsterdam"] {
        for mode in [Cautious, ReadOnly] {
            for ratio in [0.5, 0.6, 0.7, 0.75, 0.8, 0.9, 0.99] {
                let (mut app, conn) = with(Postgres, name, mode);
                open_rows(&mut app, conn, "public", "klant", 2);
                let Node::Split { id: split, .. } = app.panes.layout() else {
                    panic!("no panes");
                };
                let split = *split;
                let _ = app.update(Message::PaneResized(ResizeEvent { split, ratio }));
                let mut window = Window::new(app, SMALLEST);
                let shown = window.texts();
                let mode = mode_text(mode).unwrap();
                let whole = window.bounds(mode).expect("the mode");
                let seen = window.visible(mode).expect("the mode in view");
                let wide = datadam::ui::text_width::text_width(
                    mode,
                    datadam::ui::style::size::BODY,
                    datadam::ui::style::BOLD,
                );
                let cut = whole.width - seen.width;
                assert!(cut < 0.5 && seen.width > wide * 0.9, "{ratio}: {seen:?}");
                assert!(seen.x + seen.width <= SMALLEST.0, "{ratio}: {seen:?}");
                // No part that has only room for dots, and the name stays.
                let at = shown.iter().position(|t| t == mode).unwrap();
                let tab = shown.iter().position(|t| t == "✕").unwrap();
                let bar: Vec<_> = shown[tab + 1..at]
                    .iter()
                    .filter(|t| *t != "[Postgres]")
                    .collect();
                assert!(!bar.iter().any(|t| *t == "…"), "{ratio}: {bar:?}");
                let start: String = bar[0].chars().take_while(|c| *c != '…').collect();
                assert!(!start.is_empty() && name.starts_with(&start), "{bar:?}");
                let seen = window.visible(bar[0]).expect("the name in view");
                assert!(seen.width > 20.0, "{ratio}: {seen:?}");
            }
        }
    }
}

/// Names of one very long word and of many words.
fn long_names() -> [String; 2] {
    ["x".repeat(400), "production of the shop ".repeat(20)]
}

/// The last one with this text is whole and in this part of the window.
fn inside(window: &mut Window, label: &str, part: Rectangle) {
    let seen = window
        .visible_all(label)
        .pop()
        .unwrap_or_else(|| panic!("{label} is out of sight"));
    assert!(seen.height > 14.0, "{label} is cut: {seen:?}");
    let far = seen.position() + iced::Vector::new(seen.width, seen.height);
    assert!(
        part.contains(seen.position()) && part.contains(far),
        "{label}: {seen:?} in {part:?}"
    );
}

#[test]
fn long_names_keep_the_connection_and_the_buttons() {
    let all = Rectangle::with_size(Size::from(SMALLEST));
    for name in long_names() {
        for driver in [MySql, Postgres] {
            let mut app = app();
            let mut connection = config(driver, &name, Cautious);
            connection.host = format!("{}.example.com", "h".repeat(200));
            if driver == Postgres {
                connection.database = Some("d".repeat(63));
            }
            let conn = add(&mut app, connection);
            let table = "t".repeat(64);
            let tab = open_rows(&mut app, conn, &"s".repeat(64), &table, 6);

            let start: String = name.chars().take(4).collect();
            let mut window = Window::new(app, SMALLEST);
            let shown = window.texts();
            // In the bar: the name, cut, and the mode in full.
            let mode = shown
                .iter()
                .position(|t| t == "⚠ Cautious")
                .expect("the mode");
            let icon = shown[..mode]
                .iter()
                .rposition(|t| t == "[MySql]" || t == "[Postgres]")
                .unwrap();
            let bar = &shown[icon + 1..mode];
            assert_eq!(bar.len(), 3, "{bar:?}");
            assert!(bar[0].starts_with(&start) && bar[0].contains('…'));
            assert!(bar[1].starts_with("› ") && bar[1].ends_with('…'));
            for text in ["⚠ Cautious", &bar[0].clone()] {
                inside(&mut window, text, all);
            }
            let mode = window.bounds("⚠ Cautious").unwrap();
            assert!(mode.height < 24.0, "{mode:?}");
            // And in the tab, with room for another one.
            let close = window.visible("✕").expect("the button to close the tab");
            let title = shown.iter().position(|t| t.starts_with("sss")).unwrap();
            assert!(shown[title + 1].starts_with(&format!("· {start}")));
            assert!(shown[title + 1].contains('…') && shown[title].ends_with('…'));
            let left = window.bounds(&shown[title]).unwrap().x;
            assert!(close.x + close.width - left < 400.0);

            let mut app = window.app;
            delete_row(&mut app, tab);
            let mut window = Window::new(app, SMALLEST);
            let shown = window.texts();
            let question = below(&shown, "Delete row?");
            assert!(question.iter().any(|t| t.starts_with(&start)));
            inside(&mut window, "Delete row?", all);
            inside(&mut window, "Delete", all);
            inside(&mut window, "Cancel", all);
            let mut app = window.app;
            let _ = app.update(Message::CancelDelete);

            for columns in [1, 4, 8, 20] {
                let mut app = self::app();
                let conn = add(&mut app, config(driver, &name, Cautious));
                let tab = open_rows(&mut app, conn, &"s".repeat(64), &table, columns);
                let _ = app.update(Message::Do(Action::AddRow(tab)));
                let value = RowEditorMessage::Line(0, "13".into());
                let _ = app.update(Message::RowEditor(value));
                let mut window = Window::new(app, SMALLEST);
                inside(&mut window, "Cancel", all);
                let save = Message::RowEditor(RowEditorMessage::Save);
                let _ = window.app.update(save);
                for button in ["Add row anyway", "Back"] {
                    inside(&mut window, button, all);
                }
                let shown = window.texts();
                let editor = below(&shown, "s");
                assert!(editor.iter().any(|t| t.starts_with(&start)), "{editor:?}");
            }

            let statements = |n| vec![format!("DELETE FROM {table}, {table}"); n];
            app.confirm_run = Some(PendingRun {
                tab,
                conn,
                database: None,
                sql: "DELETE FROM t".into(),
                writes: statements(9),
                unbounded: statements(7),
                asked: Instant::now(),
            });
            let mut window = Window::new(app, SMALLEST);
            for text in ["Change every row?", "Run anyway", "Cancel"] {
                inside(&mut window, text, all);
            }
            let shown = window.texts();
            let question = below(&shown, "Change every row?");
            assert!(question[1..3].iter().any(|t| t.starts_with(&start)));
        }
    }
}

/// First the path gives way, then the server, and the name last.
#[test]
fn the_name_is_the_last_to_be_shortened() {
    let name = "The shop of Bob in production";
    let table = "a_rather_long_name_for_a_table_with_the_customers_of_the_shop";
    let mut steps = vec![];
    for width in (460..1400).rev().step_by(40) {
        let (mut app, conn) = with(Postgres, name, ReadOnly);
        open_rows(&mut app, conn, "public", table, 2);
        let (_, shown) = texts(app, (width as f32, 600.0));
        let mode = shown.iter().position(|t| t == "🔒 Read only").unwrap();
        let icon = shown[..mode]
            .iter()
            .rposition(|t| t == "[Postgres]")
            .unwrap();
        let cut: Vec<bool> = shown[icon + 1..mode]
            .iter()
            .map(|t| t.contains('…'))
            .collect();
        if steps.last() != Some(&cut) {
            steps.push(cut);
        }
    }
    let order = [
        vec![false, false, false],
        vec![false, true, false],
        vec![false, true, true],
        vec![true, true, true],
    ];
    assert_eq!(steps[..], order[..steps.len()]);
    assert!(steps.len() >= 3, "{steps:?}");
}

/// Whether something lies over what is below this text while the mouse is on
/// it.
fn has_tooltip(window: &mut Window, label: &str) -> bool {
    let bounds = window.bounds(label).unwrap_or_else(|| panic!("no {label}"));
    let top = bounds.y + bounds.height + 12.0;
    let below = Rectangle::new(
        iced::Point::new(0.0, top),
        Size::new(window.size.width, window.size.height - top),
    );
    window.hover(label);
    let with_mouse = window.pixels(&Theme::Light, 1.0).part(below);
    window.cursor = mouse::Cursor::Unavailable;
    window.send(vec![Event::Mouse(mouse::Event::CursorLeft)]);
    window.pixels(&Theme::Light, 1.0).part(below) != with_mouse
}

#[test]
fn a_shortened_text_has_a_tooltip() {
    let long = "Production ".repeat(20);
    for (name, shortened) in [("Bob-db", false), (long.trim(), true)] {
        let (mut app, conn) = with(MySql, name, Cautious);
        open_rows(&mut app, conn, "shop", "klant", 2);
        let mut window = Window::new(app, SIZE);
        assert_eq!(has_tooltip(&mut window, "⚠ Cautious"), shortened);
        // A tab never has room for the server.
        assert!(has_tooltip(&mut window, "shop.klant"));
        // Not over an open menu: it would stay there.
        let menu = Message::ShowMenuAt(datadam::app::Menu::Help, iced::Point::new(600.0, 200.0));
        let _ = window.app.update(menu);
        assert!(!has_tooltip(&mut window, "⚠ Cautious"));
        assert!(!has_tooltip(&mut window, "shop.klant"));
        let _ = window.app.update(Message::CloseMenu);
        assert!(has_tooltip(&mut window, "shop.klant"));
        // And not over a question.
        window.app.confirm_discard = Some(datadam::app::PendingDiscard::Quit);
        assert!(!has_tooltip(&mut window, "shop.klant"));
    }
}

#[test]
fn the_badges_in_the_toolbars_are_gone() {
    for mode in [Cautious, ReadOnly] {
        let (mut app, conn) = with(MySql, "Bob-db", mode);
        open_sql(&mut app, conn, None, "");
        for _ in 0..2 {
            let shown;
            (app, shown) = texts(app, SIZE);
            for badge in ["⚠ cautious", "🔒 read only"] {
                assert!(!shown.iter().any(|t| t == badge), "{badge}");
            }
            open_rows(&mut app, conn, "shop", "klant", 2);
        }
    }
}

/// The most contrast in a part of the window with what is behind it.
fn contrast(window: &mut Window, theme: &Theme, label: &str, skip: f32) -> f32 {
    let mut bounds = window.bounds(label).unwrap_or_else(|| panic!("no {label}"));
    bounds.x += skip;
    bounds.width -= skip;
    let mut pixels = window.pixels(theme, 3.0).part(bounds);
    pixels.sort_unstable();
    let behind = pixels
        .chunk_by(|a, b| a == b)
        .max_by_key(|same| same.len())
        .unwrap()[0];
    let color = |[r, g, b]: [u8; 3]| iced::Color::from_rgb8(r, g, b);
    pixels
        .iter()
        .map(|pixel| color(*pixel).relative_contrast(color(behind)))
        .fold(0.0, f32::max)
}

#[test]
fn the_bar_and_the_tabs_are_readable() {
    for mode in MODES {
        let (mut app, conn) = with(MySql, "Bob-db", mode);
        open_sql(&mut app, conn, None, "");
        open_rows(&mut app, conn, "shop", "klant", 2);
        let mut window = Window::new(app, SIZE);
        for theme in [Theme::Light, Theme::Dark] {
            let mut texts = vec![
                ("› shop › klant", 0.0),
                ("db.example.com:3306", 0.0),
                // The first is in the tab behind the other one.
                ("· Bob-db", 0.0),
            ];
            // Not the mark in front of it, which can be a picture.
            texts.extend(mode_text(mode).map(|text| (text, 24.0)));
            for (text, skip) in texts {
                let contrast = contrast(&mut window, &theme, text, skip);
                assert!(contrast >= 4.5, "{text}, {mode:?}, {theme}: {contrast}");
            }
        }
        // And in the tab in front.
        let tab = window.app.tabs[0].id;
        let _ = window.app.update(Message::Do(Action::CloseTab(tab)));
        for theme in [Theme::Light, Theme::Dark] {
            let contrast = contrast(&mut window, &theme, "· Bob-db", 0.0);
            assert!(contrast >= 4.5, "{mode:?}, {theme}: {contrast}");
        }
    }
}

/// An SQL tab on a fake server that answers, with the worker in between.
struct Live {
    window: Window,
    server: Arc<FakeDatabase>,
    conn: ConnId,
    tab: u64,
}

impl Live {
    async fn new(driver: DriverKind, in_settings: Option<&str>) -> Self {
        let server = Arc::new(FakeDatabase::with_flavor(driver));
        let mut app = App::new(Ports {
            connector: Arc::new(FakeConnector::to(server.clone())),
            ..datadam_core::testing::ports()
        });
        app.motion.enabled = false;
        let mut connection = config(driver, "Bob-db", Normal);
        connection.save_password = false;
        connection.database = in_settings.map(str::to_string);
        let conn = add(&mut app, connection);
        let mut live = Self {
            window: Window::new(app, SIZE),
            server,
            conn,
            tab: 0,
        };
        let open = Action::OpenSql {
            conn,
            database: None,
            sql: String::new(),
        };
        live.window.update(Message::Do(open)).await;
        live.tab = live.window.app.active_tab.unwrap();
        live.choose(None).await;
        live
    }

    async fn choose(&mut self, database: Option<&str>) {
        let choice = datadam::app::DbChoice(database.map(str::to_string));
        let tab = self.tab;
        self.window.update(Message::SetDatabase(tab, choice)).await;
    }

    /// Runs `sql`, after which the server says that the session is there.
    async fn run(&mut self, sql: &str, then_in: Result<Option<&str>, DbError>) {
        *self.server.current_database.lock().unwrap() =
            then_in.map(|database| database.map(str::to_string));
        self.type_sql(sql).await;
        let tab = self.tab;
        let run = Message::Run { tab, script: true };
        self.window.update(run).await;
        assert!(!self.running(), "{sql} has an answer");
    }

    async fn type_sql(&mut self, sql: &str) {
        let tab = self.tab;
        let all = iced::widget::text_editor::Action::SelectAll;
        self.window.update(Message::Editor(tab, all)).await;
        let edit = iced::widget::text_editor::Edit::Paste(Arc::new(sql.to_string()));
        let edit = iced::widget::text_editor::Action::Edit(edit);
        self.window.update(Message::Editor(tab, edit)).await;
    }

    fn running(&self) -> bool {
        self.window.app.tab(self.tab).unwrap().kind.is_busy()
    }

    /// What the bar has between the name and the server.
    fn path(&self) -> String {
        let texts = self.window.texts();
        let bar = texts.iter().rposition(|t| t.starts_with("db.example.com"));
        let bar = &texts[..bar.expect("a server in the bar")];
        let name = bar.iter().rposition(|t| t == "Bob-db").unwrap();
        bar[name + 1..].join(" ")
    }

    fn questions(&self) -> usize {
        *self.server.database_questions.lock().unwrap()
    }
}

#[tokio::test]
async fn a_typed_use_is_shown() {
    for driver in [MySql, MariaDb] {
        let mut live = Live::new(driver, Some("shop")).await;
        assert_eq!(live.path(), "› shop", "from the settings, before any run");
        live.run("USE archive", Ok(Some("archive"))).await;
        assert_eq!(live.path(), "› archive");
        assert_eq!(live.questions(), 1);
        // Also when the script fails after it.
        *live.server.session_error.lock().unwrap() = Some(DbError::Query("no".into()));
        live.run("USE crm; SELECT nope", Ok(Some("crm"))).await;
        assert_eq!(live.path(), "› crm");
    }
}

#[tokio::test]
async fn none_after_a_choice_shows_where_the_session_still_is() {
    let mut live = Live::new(MySql, None).await;
    live.choose(Some("shop")).await;
    live.run("SELECT 1", Ok(None)).await;
    live.choose(None).await;
    assert_eq!(live.path(), "› shop", "before another run");
    live.run("SELECT 1", Ok(Some("shop"))).await;
    assert_eq!(live.path(), "› shop");

    // Only choosing one does nothing to the session.
    live.choose(Some("crm")).await;
    live.choose(None).await;
    assert_eq!(live.path(), "› shop");

    // Nobody asked, and it may not be there.
    for (sql, error) in [
        ("USE archive", None),
        ("SELECT nope", Some(DbError::Query("no".into()))),
    ] {
        live.choose(Some("shop")).await;
        *live.server.session_error.lock().unwrap() = error;
        live.run(sql, Ok(None)).await;
        assert_eq!(live.path(), "› shop", "the chosen one");
        live.choose(None).await;
        assert_eq!(live.path(), "› database unknown", "{sql}");
    }
}

#[tokio::test]
async fn no_database_says_so() {
    let mut live = Live::new(MariaDb, None).await;
    assert_eq!(live.path(), "› no database", "before any run");
    live.run("SELECT 1", Ok(None)).await;
    assert_eq!(live.path(), "› no database");
    // The one in the settings is no more.
    let mut live = Live::new(MariaDb, Some("shop")).await;
    live.run("SELECT 1", Ok(None)).await;
    assert_eq!(live.path(), "› no database");
}

#[tokio::test]
async fn a_failed_question_is_no_error_of_the_run() {
    let mut live = Live::new(MySql, Some("shop")).await;
    let failed = || Err(DbError::Query("question failed".into()));
    live.run("SELECT 1", failed()).await;
    assert_eq!(live.path(), "› database unknown");
    let app = &live.window.app;
    let datadam::app::TabKind::Sql(s) = &app.tab(live.tab).unwrap().kind else {
        panic!("an SQL tab");
    };
    assert_eq!(s.query.error_text(), None);
    assert_eq!(s.query.results.len(), 1);
    let texts = live.window.texts();
    assert!(!texts.iter().any(|t| t.contains("question failed")));
    // The next answer is shown again.
    live.run("SELECT 1", Ok(Some("shop"))).await;
    assert_eq!(live.path(), "› shop");
}

#[tokio::test]
async fn a_new_session_starts_over() {
    let lost = || Some(DbError::Unreachable("gone".into()));
    // Lost in a run.
    let mut live = Live::new(MySql, Some("shop")).await;
    live.run("USE archive", Ok(Some("archive"))).await;
    *live.server.session_error.lock().unwrap() = lost();
    live.run("SELECT 1", Ok(Some("archive"))).await;
    assert_eq!(live.path(), "› shop", "lost in a run");
    assert_eq!(live.questions(), 1, "a session that is gone is not asked");
    assert_eq!(
        *live.server.sessions.lock().unwrap(),
        1,
        "nor opened for it"
    );

    // Lost in a commit.
    live.run("USE archive", Ok(Some("archive"))).await;
    live.run("START TRANSACTION", Ok(Some("archive"))).await;
    assert_eq!(live.path(), "› archive");
    *live.server.session_error.lock().unwrap() = lost();
    let end = Message::EndTransaction {
        tab: live.tab,
        commit: true,
    };
    live.window.update(end).await;
    assert_eq!(live.path(), "› shop", "lost in a commit");

    // Disconnected.
    live.run("USE archive", Ok(Some("archive"))).await;
    let disconnect = Action::Disconnect(live.conn);
    live.window.update(Message::Do(disconnect)).await;
    assert_eq!(live.path(), "› shop", "disconnected");

    // Never opened.
    *live.server.open_error.lock().unwrap() = lost();
    live.run("SELECT 1", Ok(Some("archive"))).await;
    assert_eq!(live.path(), "› shop", "never opened");
}

/// The server closed the session while nobody used it.
#[tokio::test]
async fn a_session_that_is_gone_runs_nothing_where_the_bar_did_not_say() {
    const CHANGE: &str = "DELETE FROM klant WHERE id = 12";
    let back = "The server closed this tab's session, so it is back in shop. \
                Nothing was run; run it again.";
    let nowhere = "The server closed this tab's session, so it is in no database now. \
                   Nothing was run; run it again.";
    let unknown = || Err(DbError::Other("no answer".into()));
    for mode in [Normal, Cautious] {
        for (in_settings, was_in, told, after) in [
            (Some("shop"), Ok(Some("archive")), Some(back), "› shop"),
            (Some("shop"), unknown(), Some(back), "› shop"),
            (Some("shop"), Ok(None), Some(back), "› shop"),
            (Some("shop"), Ok(Some("shop")), None, "› shop"),
            (None, Ok(Some("archive")), Some(nowhere), "› no database"),
            (None, unknown(), Some(nowhere), "› no database"),
            (None, Ok(None), None, "› no database"),
        ] {
            let mut live = Live::new(MariaDb, in_settings).await;
            let mut settings = live.window.app.config.get(live.conn).unwrap().clone();
            settings.mode = mode;
            live.window.app.config.upsert(settings);
            live.run("SELECT 1", was_in).await;
            live.window.app.toasts.clear();
            let gone = DbError::Unreachable("gone".into());
            *live.server.probe_error.lock().unwrap() = Some(gone);
            let now_in = Ok(in_settings);
            live.run(CHANGE, now_in.clone()).await;
            if live.window.app.confirm_run.is_some() {
                live.window.update(Message::ConfirmRun).await;
            }
            let ran = |live: &Live| {
                let executed = live.server.executed.lock().unwrap();
                executed.iter().filter(|sql| *sql == CHANGE).count()
            };
            let error = |live: &Live| {
                let tab = live.window.app.tab(live.tab).unwrap();
                tab.kind.query().unwrap().error_text().map(String::from)
            };
            assert_eq!(error(&live).as_deref(), told);
            assert_eq!(ran(&live), usize::from(told.is_none()));
            assert_eq!(live.path(), after);
            if told.is_none() {
                continue;
            }
            // That is all there is to tell: nothing was rolled back.
            let toasts = &live.window.app.toasts;
            assert_eq!(toasts.len(), 1, "{:?}", live.window.app.log);
            live.run(CHANGE, now_in).await;
            if live.window.app.confirm_run.is_some() {
                live.window.update(Message::ConfirmRun).await;
            }
            assert_eq!((error(&live), ran(&live)), (None, 1));
        }
    }
}

/// The run brings a new session there by itself.
#[tokio::test]
async fn a_session_that_is_gone_goes_on_in_the_chosen_database() {
    let mut live = Live::new(MySql, Some("shop")).await;
    live.run("USE archive", Ok(Some("archive"))).await;
    live.choose(Some("crm")).await;
    *live.server.probe_error.lock().unwrap() = Some(DbError::Unreachable("gone".into()));
    live.run("SELECT 2", Ok(Some("crm"))).await;
    assert!(
        live.server
            .executed
            .lock()
            .unwrap()
            .contains(&"SELECT 2".into())
    );
}

#[tokio::test]
async fn with_a_database_chosen_nothing_is_asked() {
    let mut live = Live::new(MySql, None).await;
    live.choose(Some("shop")).await;
    live.run("USE archive", Ok(Some("archive"))).await;
    live.run("SELECT 1", Ok(Some("archive"))).await;
    assert_eq!(live.questions(), 0);
    assert_eq!(live.path(), "› shop");
}

#[tokio::test]
async fn postgres_is_not_asked() {
    let mut live = Live::new(Postgres, Some("shop")).await;
    live.run("SET search_path TO crm", Ok(Some("crm"))).await;
    assert_eq!(live.questions(), 0);
    assert_eq!(live.path(), "› shop");
}

/// A run that is refused never reaches the session.
#[tokio::test]
async fn a_refused_run_changes_nothing() {
    let mut live = Live::new(MySql, Some("shop")).await;
    live.run("USE archive", Ok(Some("archive"))).await;
    let mut settings = live.window.app.config.get(live.conn).unwrap().clone();
    settings.mode = ReadOnly;
    live.window.app.config.upsert(settings);
    live.run("DROP TABLE t", Ok(Some("crm"))).await;
    assert_eq!(live.path(), "› archive");
    assert_eq!(live.questions(), 1);
}

/// Changes the settings of a connection in its window, and saves them.
fn change(app: &mut App, conn: ConnId, changes: Vec<DialogMessage>) {
    let _ = app.update(Message::Do(Action::EditConnection(conn)));
    for change in changes.into_iter().chain([DialogMessage::Save]) {
        let _ = app.update(Message::Dialog(change));
    }
    assert!(app.dialog.is_none());
    // Without the message that it was saved.
    app.toasts.clear();
}

/// The width of the navigator as a part of that of the window.
fn navigator(app: &mut App, ratio: f32) {
    use iced::widget::pane_grid::{Node, ResizeEvent};
    let Node::Split { id: split, .. } = app.panes.layout() else {
        panic!("no panes");
    };
    let split = *split;
    let _ = app.update(Message::PaneResized(ResizeEvent { split, ratio }));
}

/// Two connections with this name and an "A" or a "B" behind it, on two ports
/// of one computer, each with an SQL tab. The one with "B" is in front.
fn two_alike(name: &str, mode: ConnectionMode) -> (App, [ConnId; 2]) {
    let mut app = app();
    let conns = [("A", 32841), ("B", 32845)].map(|(end, port)| {
        let mut connection = config(Postgres, &format!("{name} {end}"), mode);
        connection.host = "127.0.0.1".into();
        connection.port = port;
        let conn = add(&mut app, connection);
        let sql = "update klant set bedrag = 5 where id = 1";
        open_sql(&mut app, conn, None, sql);
        conn
    });
    (app, conns)
}

const LONG: &str = "Productiedatabase van de klantenservice in Hilversum en omgeving";

/// The texts of the bar: those after the button that closes the last tab.
fn bar_of(texts: &[String]) -> Vec<String> {
    let close = texts.iter().rposition(|t| t == "✕").expect("a tab");
    let bar = texts[close + 1..].iter().filter(|t| *t != "[Postgres]");
    let end = |t: &&String| !t.contains("Run") && !t.contains("Database:");
    bar.take_while(end).cloned().collect()
}

#[test]
fn long_names_that_differ_at_the_end_differ_everywhere() {
    let (mut app, conns) = two_alike(LONG, Normal);
    let tabs: Vec<u64> = app.tabs.iter().map(|t| t.id).collect();
    for (i, (end, port)) in [("A", ":32841"), ("B", ":32845")].into_iter().enumerate() {
        let _ = app.update(Message::Do(Action::ActivateTab(tabs[i])));
        let mut window = Window::new(app, SMALLEST);
        let shown = window.texts();
        let is_name = |t: &&String| t.starts_with("Pr") && t.contains('…');
        let ends = |t: &String| t.ends_with(&format!(" {end}"));
        // The navigator, which comes first, has them both.
        let first_tab = shown.iter().position(|t| t.starts_with("· ")).unwrap();
        let names: Vec<_> = shown[..first_tab].iter().filter(is_name).collect();
        assert_eq!(names.len(), 2, "{shown:?}");
        assert!(ends(names[i]) && !ends(names[1 - i]), "{names:?}");
        let mut in_view = names.into_iter().cloned().collect::<Vec<_>>();
        // The tabs too.
        let labels: Vec<_> = shown.iter().filter(|t| t.starts_with("· Prod")).collect();
        assert_eq!(labels.len(), 2, "{shown:?}");
        assert!(ends(labels[i]) && !ends(labels[1 - i]), "{labels:?}");
        in_view.push(labels[i].clone());
        // And the bar has the port as well.
        let bar = bar_of(&shown);
        assert!(is_name(&&bar[0]) && ends(&bar[0]), "{bar:?}");
        assert!(bar[1..].iter().any(|t| t.ends_with(port)), "{bar:?}");
        in_view.extend(bar.into_iter().filter(|t| ends(t) || t.ends_with(port)));
        for text in in_view {
            inside(&mut window, &text, Rectangle::with_size(SMALLEST.into()));
        }
        app = window.app;
    }
    assert_ne!(conns[0], conns[1]);
}

/// With the navigator as wide as it gets there is little room for the bar.
#[test]
fn a_narrow_bar_keeps_the_end_of_the_name_and_the_port() {
    for ratio in [0.3, 0.5, 0.6, 0.7, 0.75] {
        let (mut app, _) = two_alike(LONG, Normal);
        navigator(&mut app, ratio);
        let mut window = Window::new(app, SMALLEST);
        let bar = bar_of(&window.texts());
        assert!(bar[0].starts_with('P') && bar[0].ends_with('B'), "{bar:?}");
        let port = bar.iter().find(|t| t.ends_with(":32845"));
        let port = port.unwrap_or_else(|| panic!("{ratio}: {bar:?}"));
        for text in [&bar[0], port] {
            inside(&mut window, text, Rectangle::with_size(SMALLEST.into()));
        }
    }
}

/// Also in the windows that change data, with a name of any length.
#[test]
fn windows_keep_the_end_of_the_name_and_the_port() {
    for name in long_names() {
        let (mut app, [_, conn]) = two_alike(name.trim(), Cautious);
        let mut connection = app.config.get(conn).unwrap().clone();
        connection.host = format!("{}.example.com", "h".repeat(200));
        app.config.upsert(connection);
        let tab = app.active_tab.unwrap();
        run(&mut app, tab);
        assert!(app.confirm_run.is_some());
        let (_, shown) = texts(app, SMALLEST);
        let ends = |end: &str| shown.iter().any(|t| t.contains('…') && t.ends_with(end));
        assert!(ends(" B") && ends(":32845)"), "{shown:?}");

        let (mut app, conn) = with(Postgres, &format!("{} B", name.trim()), Normal);
        let tab = open_rows(&mut app, conn, "public", "klant", 2);
        delete_row(&mut app, tab);
        let (_, shown) = texts(app, SMALLEST);
        let question = below(&shown, "Delete row?");
        assert!(
            question
                .iter()
                .any(|t| t.contains('…') && t.ends_with(" B"))
        );
    }
}

/// The filters push the other button out of a small window.
#[test]
fn old_rows_have_a_refresh_button_in_reach() {
    for (size, ratio) in [(SIZE, 0.2), (SMALLEST, 0.3), (SMALLEST, 0.75)] {
        for name in ["Shop", LONG] {
            let (mut app, conn) = with(MySql, name, Normal);
            let tab = open_rows(&mut app, conn, "shop", "klant", 2);
            navigator(&mut app, ratio);
            change(&mut app, conn, vec![DialogMessage::Port("32845".into())]);
            let mut window = Window::new(app, size);
            let all = Rectangle::with_size(size.into());
            inside(&mut window, "⟳ Refresh", all);
            let button = window.visible_all("⟳ Refresh").pop().unwrap();
            let start = "Loaded before the settings of ";
            let texts = window.texts();
            let reason = texts.iter().find(|t| t.starts_with(start)).unwrap();
            let reason = window.visible(reason).unwrap();
            assert!(button.y < reason.y + reason.height && reason.y < button.y + button.height);

            window.click_at(button.center());
            assert!(window.app.data_tab(tab).unwrap().query.running);
            // Not twice.
            let asked = window.sent.len();
            window.click_at(button.center());
            let again = window.sent[asked..].iter();
            let reloads = |m: &&Message| matches!(m, Message::Do(Action::ReloadData(_)));
            assert_eq!(again.filter(reloads).count(), 0);
        }
    }
}

fn one_row() -> ResultSet {
    ResultSet {
        columns: vec![ColumnMeta {
            name: "id".into(),
            type_name: "INT".into(),
            origin: None,
        }],
        rows: vec![vec![Cell::Text("12".into())]],
        ..ResultSet::default()
    }
}

const OLD: &str = "Loaded before the settings of Shop changed";

/// Whether the tab in front says that what it has is old, in view.
fn says_old(app: App) -> (App, bool) {
    let mut window = Window::new(app, SMALLEST);
    let old = window.shows(OLD);
    if old {
        inside(&mut window, OLD, Rectangle::with_size(SMALLEST.into()));
    }
    (window.app, old)
}

#[test]
fn sql_results_from_before_other_settings_say_so() {
    for mode in MODES {
        let (mut app, conn) = with(Postgres, "Shop", mode);
        let tab = open_sql(&mut app, conn, None, "select * from klant");
        let run = Message::Run { tab, script: false };
        let port = |port: &str| vec![DialogMessage::Port(port.into())];
        // Nothing there yet.
        change(&mut app, conn, port("32841"));
        let (mut app, old) = says_old(app);
        assert!(!old);
        let _ = app.update(run.clone());
        answer(&mut app, tab, Ok(vec![one_row()]));
        // A new name is no other server.
        change(&mut app, conn, vec![DialogMessage::Name("Shop".into())]);
        let (mut app, old) = says_old(app);
        assert!(!old);

        change(&mut app, conn, port("32845"));
        let (mut app, old) = says_old(app);
        assert!(old);
        // It is only said: the rows stay, and another run goes on.
        let _ = app.update(run.clone());
        assert!(app.tab(tab).unwrap().kind.is_busy());
        answer(&mut app, tab, Ok(vec![one_row()]));
        let (mut app, old) = says_old(app);
        assert!(!old);

        // The answer to what was asked before the change.
        let _ = app.update(run);
        change(&mut app, conn, port("32841"));
        answer(&mut app, tab, Ok(vec![one_row()]));
        assert!(says_old(app).1);
    }
}

#[test]
fn relations_from_before_other_settings_say_so() {
    for mode in MODES {
        let (mut app, conn) = with(Postgres, "Shop", mode);
        let rows = open_rows(&mut app, conn, "public", "klant", 2);
        let relations = open(&mut app, Action::ShowRelations(rows, 0));
        assert_ne!(rows, relations);
        let (mut app, old) = says_old(app);
        assert!(!old);

        change(&mut app, conn, vec![DialogMessage::Port("32845".into())]);
        let (mut app, old) = says_old(app);
        assert!(old);
        // The same row of the rows that are old too.
        let _ = app.update(Message::Do(Action::ActivateTab(rows)));
        assert_eq!(open(&mut app, Action::ShowRelations(rows, 0)), relations);
        assert!(app.tab(relations).is_some());

        // The row as it is on the new server is another one.
        let _ = app.update(Message::Do(Action::ActivateTab(rows)));
        let _ = app.update(Message::Do(Action::ReloadData(rows)));
        let mut row = one_row();
        row.columns.push(ColumnMeta {
            name: "column_1".into(),
            ..row.columns[0].clone()
        });
        row.rows[0].push(Cell::Text("12".into()));
        answer(&mut app, rows, Ok(vec![row]));
        let new = open(&mut app, Action::ShowRelations(rows, 0));
        assert_ne!(new, relations);
        assert!(!says_old(app).1);
    }
}

/// Rows of a connection that is read only cannot be changed anyway, but are
/// just as much from another server.
#[test]
fn old_rows_that_are_read_only_say_so_too() {
    let (mut app, conn) = with(MySql, "Shop", ReadOnly);
    open_rows(&mut app, conn, "shop", "klant", 2);
    change(&mut app, conn, vec![DialogMessage::Port("32845".into())]);
    let (app, old) = says_old(app);
    assert!(old);
    let mut window = Window::new(app, SMALLEST);
    inside(
        &mut window,
        "⟳ Refresh",
        Rectangle::with_size(SMALLEST.into()),
    );
}

/// What was sent to one server is not told with the name of another.
#[tokio::test]
async fn a_changed_row_is_told_with_the_name_it_was_sent_with() {
    for delete in [false, true] {
        let server = Arc::new(FakeDatabase::with_flavor(Postgres));
        let mut app = App::new(Ports {
            connector: Arc::new(FakeConnector::to(server)),
            ..datadam_core::testing::ports()
        });
        app.motion.enabled = false;
        let mut connection = config(Postgres, "Test", Normal);
        connection.save_password = false;
        let conn = add(&mut app, connection);
        let mut window = Window::new(app, SIZE);
        window.update(Message::Do(Action::Connect(conn))).await;
        let app = &mut window.app;
        let tab = open_rows(app, conn, "public", "klant", 2);
        let sent = if delete {
            delete_row(app, tab);
            app.update(Message::ConfirmDelete)
        } else {
            let _ = app.update(Message::Do(Action::AddRow(tab)));
            let value = RowEditorMessage::Line(0, "13".into());
            let _ = app.update(Message::RowEditor(value));
            let sent = app.update(Message::RowEditor(RowEditorMessage::Save));
            let _ = app.update(Message::RowEditor(RowEditorMessage::Cancel));
            sent
        };
        assert!(app.row_editor.is_none());
        let changes = vec![
            DialogMessage::Name("Production".into()),
            DialogMessage::Host("production.example.com".into()),
        ];
        change(app, conn, changes);
        window.finish(sent).await;

        let what = if delete {
            "Deleted row id = 12"
        } else {
            "Added a row"
        };
        let app = &window.app;
        let said = format!("public.klant · Test: {what}");
        let toasts: Vec<_> = app.toasts.iter().map(|t| &t.body).collect();
        assert!(toasts.iter().any(|t| t.starts_with(&said)), "{toasts:?}");
        let logged = format!("[public.klant · Test] Saved: {what}");
        assert!(app.log.iter().any(|l| l.contains(&logged)), "{:?}", app.log);
    }
}
