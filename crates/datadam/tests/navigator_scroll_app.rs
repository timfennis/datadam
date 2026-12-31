//! The scrollbar of the navigator, the rows that stay at the top, and what
//! stays in view when lists change.

mod navigator;
mod window;

use std::time::{Duration, Instant};

use datadam::app::{Action, Load, Menu, Message, Node};
use datadam::ui::icon::Icon;
use datadam::worker::Response;
use datadam_core::domain::TableKind;
use datadam_core::domain::{ConnId, ConnectionMode};
use iced::keyboard::key::Named;
use iced::{Event, Point, Rectangle, Theme, mouse};
use iced_test::futures::futures::executor::block_on;
use navigator::*;
use window::Window;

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
    bar_at(window, theme, window.now).map(|(start, end, _)| (start, end))
}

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
        let now = window.now;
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
    let now = window.now;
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
    // Not with `hold`: the second click is at the time that it is.
    let fold = window.app.folds.get_mut(&node).expect("it folds");
    fold.at = window.now - Duration::from_millis(70);
    let _ = window.app.update(Message::Toggle(node.clone()));
    settle(&mut window);
    let top = window.app.nav_view.top;
    assert!(top < 2000.0 && top > 11.0 * 24.0, "{top}");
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

/// The middle of the row with this name, the lowest one: its own place can be
/// behind the rows that stay.
fn middle(window: &mut Window, name: &str) -> f32 {
    let rows = window.visible_all(name);
    rows.last()
        .unwrap_or_else(|| panic!("no {name}"))
        .center_y()
}

/// [`inside_a_database`], with "db_05" above it open and loading.
fn loading_above_the_view(animate: bool) -> (Window, Node, Node) {
    let (mut window, node) = inside_a_database(false);
    let above = sibling(&node, "db_05");
    let Node::Db(id, name) = above.clone() else {
        unreachable!();
    };
    let state = window.app.conns.get_mut(&id).expect("the connection");
    state.tables.insert(name, Load::Loading);
    window.app.expanded.insert(above.clone());
    settle(&mut window);
    window.app.motion.enabled = animate;
    (window, node, above)
}

/// All frames of the fold that started, if any, with `check` for each.
fn frames(window: &mut Window, node: &Node, mut check: impl FnMut(&mut Window, u64)) {
    let folds = window.app.motion.enabled && window.app.folds.contains_key(node);
    if folds {
        hold(window, node);
    }
    for ms in (0..200).step_by(10) {
        if folds {
            after(window, node, ms);
        }
        settle(window);
        check(window, ms);
    }
    window.app.folds.remove(node);
    settle(window);
    check(window, 200);
}

#[test]
fn a_list_that_arrives_above_does_not_move_what_is_in_view() {
    let error = || Err("no route to the server ".repeat(20));
    for animate in [false, true] {
        for tables in [Ok(many(300)), error()] {
            for selected in ["db_10", "Shop", "db_20"] {
                let (mut window, node, above) = loading_above_the_view(animate);
                let selected = match (selected, &node) {
                    ("Shop", Node::Db(id, _)) => Node::Conn(*id),
                    _ => sibling(&node, selected),
                };
                let _ = window.app.update(Message::Select(selected.clone()));
                settle(&mut window);
                let names = ["Shop", "db_10", "table_0076", "table_0080"];
                let places = names.map(|name| middle(&mut window, name));
                let what = format!("{animate}, {selected:?}");
                block_on(window.update(tables_of(&above, tables.clone())));
                frames(&mut window, &above, |window, ms| {
                    let now = names.map(|name| middle(window, name));
                    for (now, before) in now.iter().zip(places) {
                        assert!((now - before).abs() < 0.01, "{what}, {ms}: {now}, {before}");
                    }
                });
                assert_eq!(window.app.selected, Some(selected));
            }
        }
    }
}

#[test]
fn a_user_can_scroll_while_a_list_arrives_above() {
    let (mut window, _, above) = loading_above_the_view(true);
    block_on(window.update(tables_of(&above, Ok(many(300)))));
    hold(&mut window, &above);
    after(&mut window, &above, 30);
    settle(&mut window);
    let before = middle(&mut window, "table_0080");
    wheel(&mut window, 40.0);
    let bar = Point::new(tree_end(&window) - 3.0, 300.0);
    for ms in (30..200).step_by(10) {
        after(&mut window, &above, ms);
        settle(&mut window);
        let now = middle(&mut window, "table_0080");
        assert!((before - now - 40.0).abs() < 0.01, "{ms}: {before}, {now}");
    }
    // With the scrollbar too.
    let (mut window, _, above) = loading_above_the_view(true);
    block_on(window.update(tables_of(&above, Ok(many(300)))));
    hold(&mut window, &above);
    after(&mut window, &above, 30);
    settle(&mut window);
    window.move_to(bar);
    mouse_button(&mut window, mouse::Event::ButtonPressed);
    window.move_to(Point::new(bar.x, 0.0));
    after(&mut window, &above, 60);
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, 0.0);
}

/// The row at `name` stays at `at` with `below` right below it.
fn check_row(window: &mut Window, name: &str, at: f32, below: &str, what: &str) {
    let now = middle(window, name);
    assert!((now - at).abs() < 0.01, "{what}, {name}: {now}, {at}");
    let by = middle(window, below) - now;
    assert!((by - 24.0).abs() < 0.01, "{what}, {below}: {by}");
    assert_eq!(window.visible_all(name).len(), 1, "{what}, {name}");
}

#[test]
fn a_refresh_of_a_row_that_stays_leaves_it_in_view() {
    for animate in [false, true] {
        for works in [false, true] {
            let what = format!("{animate}, {works}");
            // Of a database.
            let (mut window, node) = inside_a_database(animate);
            let Node::Db(id, name) = node.clone() else {
                unreachable!();
            };
            let at = middle(&mut window, "db_10");
            let _ = window.app.update(Message::Do(Action::LoadTables(id, name)));
            settle(&mut window);
            check_row(&mut window, "db_10", at, "Loading tables…", &what);
            let (tables, first) = match works {
                true => (Ok(many(200)), "table_0000"),
                false => (Err("gone".into()), "gone"),
            };
            block_on(window.update(tables_of(&node, tables)));
            window.app.toasts.clear();
            frames(&mut window, &node, |window, ms| {
                check_row(window, "db_10", at, first, &format!("{what}, {ms}"));
            });

            // And of its connection.
            wheel(&mut window, 500.0);
            window.move_to(AWAY);
            settle(&mut window);
            let at = middle(&mut window, "Shop");
            let _ = window.app.update(Message::Do(Action::RefreshDatabases(id)));
            settle(&mut window);
            check_row(&mut window, "Shop", at, "Loading databases…", &what);
            let names = (0..30).map(|i| format!("db_{i:02}")).collect();
            let (names, first) = match works {
                true => (Ok(names), "db_00"),
                false => (Err("gone".into()), "gone"),
            };
            let loaded = Response::Databases(id, names);
            block_on(window.update(Message::Worker(loaded)));
            window.app.toasts.clear();
            frames(&mut window, &Node::Conn(id), |window, ms| {
                check_row(window, "Shop", at, first, &format!("{what}, {ms}"));
            });
        }
    }
}

#[test]
fn a_refresh_of_a_row_in_view_leaves_it_where_it_is() {
    let (mut window, node) = inside_a_database(false);
    let Node::Db(id, name) = node.clone() else {
        unreachable!();
    };
    wheel(&mut window, -10_000.0);
    wheel(&mut window, 150.0);
    settle(&mut window);
    let at = middle(&mut window, "db_10");
    let _ = window.app.update(Message::Do(Action::LoadTables(id, name)));
    settle(&mut window);
    check_row(&mut window, "db_10", at, "Loading tables…", "loading");
    block_on(window.update(tables_of(&node, Ok(many(200)))));
    settle(&mut window);
    check_row(&mut window, "db_10", at, "table_0000", "loaded");
}

#[test]
fn a_row_that_is_partly_pushed_out_comes_back_smoothly() {
    let (mut window, node) = inside_a_database(true);
    let area = tree_area(&window);
    // The next database is 34 px below the top: 10 px of this one shows.
    wheel(&mut window, -10_000.0);
    wheel(&mut window, 212.0 * 24.0 - 34.0);
    settle(&mut window);
    let start = middle(&mut window, "db_10");
    assert!((start - area.y - 22.0).abs() < 0.1, "{start}");
    window.click_at(Point::new(100.0, area.y + 30.0));
    window.move_to(AWAY);
    assert!(!window.app.is_open(&node));
    let mut last = start;
    let mut moved = Vec::new();
    frames(&mut window, &node, |window, _| {
        let now = middle(window, "db_10");
        moved.push(now - last);
        last = now;
    });
    assert_eq!(moved[0], 0.0);
    assert!(
        moved.iter().all(|by| *by >= -0.01 && *by < 6.0),
        "{moved:?}"
    );
    assert!((last - area.y - 36.0).abs() < 0.1, "{last}");
}

/// Else the app would draw all the time.
#[test]
fn no_frames_are_asked_for_while_nothing_moves() {
    use iced::window::RedrawRequest;
    let (mut window, _) = many_tables(200, SIZE);
    window.app.motion.enabled = true;
    let over = Point::new(100.0, 300.0);
    for (at, what) in [(over, "over the tree"), (AWAY, "away")] {
        window.move_to(at);
        window.redraw();
        assert_eq!(window.next_frame, RedrawRequest::NextFrame, "{what}");
        let start = window.now;
        for ms in [100, 300, 400] {
            window.redraw_at(start + Duration::from_millis(ms));
        }
        assert_eq!(window.next_frame, RedrawRequest::Wait, "{what}");
    }
    // After scrolling it waits until the scrollbar has to go.
    press(&mut window, Named::ArrowDown);
    wheel(&mut window, 100.0);
    window.move_to(AWAY);
    window.redraw();
    let start = window.now;
    window.redraw_at(start + Duration::from_millis(400));
    let goes = start + Duration::from_millis(1000);
    assert_eq!(window.next_frame, RedrawRequest::At(goes));
    for ms in [1000, 1300] {
        window.redraw_at(start + Duration::from_millis(ms));
    }
    assert_eq!(window.next_frame, RedrawRequest::Wait);
}

fn key(key: Named) -> Message {
    let in_filter = false;
    Message::NavigatorKey { key, in_filter }
}

/// Goes through what folds since then, without a frame before it.
fn all_folds(window: &mut Window) {
    let start = window.app.motion.now;
    for ms in (0..400).step_by(20) {
        let at = start + Duration::from_millis(ms);
        let _ = window.app.update(Message::Frame(at));
        settle(window);
    }
}

#[test]
fn a_database_opened_with_a_key_is_in_view_when_its_tables_come_at_once() {
    for animate in [false, true] {
        for late in [false, true] {
            for tables in [Ok(many(200)), Err("gone".into())] {
                let (mut window, node) = database_at_the_bottom();
                window.app.motion.enabled = animate;
                let Node::Db(id, name) = node.clone() else {
                    unreachable!();
                };
                let state = window.app.conns.get_mut(&id).expect("the connection");
                state.tables.insert(name, Load::Loading);
                wheel(&mut window, 1000.0);
                settle(&mut window);
                assert!(!row_in_view(&mut window, "db_10"));
                // No frame in between, and maybe nothing of the key was done.
                let task = window.app.update(key(Named::ArrowRight));
                let loaded = tables_of(&node, tables.clone());
                if late {
                    let loaded = window.app.update(loaded);
                    block_on(window.finish(task));
                    block_on(window.finish(loaded));
                } else {
                    block_on(window.finish(task));
                    block_on(window.update(loaded));
                }
                all_folds(&mut window);
                let what = format!("{animate}, {late}, {}", tables.is_ok());
                assert!(row_in_view(&mut window, "db_10"), "{what}");
            }
        }
    }
}

#[test]
fn a_key_past_the_edge_is_in_view_when_a_list_arrives_above_at_once() {
    for animate in [false, true] {
        let error = Err("no route to the server ".repeat(20));
        for tables in [Ok(many(200)), error] {
            let (mut window, node) = loading_above(&["db_05"]);
            window.app.motion.enabled = animate;
            block_on(window.update(key(Named::ArrowDown)));
            let above = sibling(&node, "db_05");
            block_on(window.update(tables_of(&above, tables)));
            all_folds(&mut window);
            assert_eq!(window.app.selected, Some(sibling(&node, "db_11")));
            assert!(row_in_view(&mut window, "db_11"), "{animate}");
        }
    }
}

/// The frame says that the view is where it stays, and the app hears of the list
/// just before that.
#[test]
fn a_list_that_arrives_with_the_frame_after_a_key_leaves_its_row_in_view() {
    let error = || Err("no route to the server ".repeat(20));
    for animate in [false, true] {
        for tables in [Ok(many(200)), error()] {
            let what = format!("{animate}, {}", tables.is_ok());
            let (mut window, node) = loading_above(&["db_05"]);
            window.app.motion.enabled = animate;
            block_on(window.update(key(Named::ArrowDown)));
            window.sent.clear();
            window.queued = vec![tables_of(&sibling(&node, "db_05"), tables)];
            window.redraw();
            let settled = |m: &Message| matches!(m, Message::NavigatorSettled(_));
            assert!(matches!(window.sent[0], Message::Worker(_)), "{what}");
            assert!(window.sent.iter().any(settled), "{what}");
            all_folds(&mut window);
            assert_eq!(window.app.selected, Some(sibling(&node, "db_11")));
            assert!(row_in_view(&mut window, "db_11"), "{what}");
            // And then it is over: nothing is told anymore after a scroll.
            wheel(&mut window, -10_000.0);
            settle(&mut window);
            window.sent.clear();
            settle(&mut window);
            assert!(window.sent.is_empty(), "{what}: {:?}", window.sent);
            assert_eq!(window.app.nav_view.top, 0.0, "{what}");
        }
    }
}

#[test]
fn a_tree_that_changes_in_every_frame_settles_after_the_last_change() {
    let (mut window, node) = loading_above(&["db_05"]);
    window.app.motion.enabled = false;
    block_on(window.update(key(Named::ArrowDown)));
    for count in [50, 10, 100, 1, 200] {
        let tables = tables_of(&sibling(&node, "db_05"), Ok(many(count)));
        window.queued = vec![tables];
        window.redraw();
    }
    settle(&mut window);
    assert!(row_in_view(&mut window, "db_11"));
    window.sent.clear();
    window.redraw();
    assert!(window.sent.is_empty(), "{:?}", window.sent);
}

/// The last database folds open, with the last of its tables selected by keys.
/// "db_05" is open and loading.
fn keys_while_the_last_database_opens() -> (Window, Node, Node) {
    let (mut window, node) = database_at_the_bottom();
    let (above, last) = (sibling(&node, "db_05"), sibling(&node, "db_29"));
    let Node::Db(id, name) = last.clone() else {
        unreachable!();
    };
    load_many(&mut window.app, id, &name, 12);
    let state = window.app.conns.get_mut(&id).expect("the connection");
    state.tables.insert("db_05".into(), Load::Loading);
    window.app.expanded.insert(above.clone());
    let _ = window.app.update(Message::Select(last.clone()));
    press(&mut window, Named::ArrowRight);
    for _ in 0..12 {
        press(&mut window, Named::ArrowDown);
    }
    hold(&mut window, &last);
    after(&mut window, &last, 0);
    settle(&mut window);
    (window, above, last)
}

/// Goes on with a fold of `node` from `from` on, with what arrives then.
fn arrives_during(window: &mut Window, node: &Node, above: &Node, from: u64) {
    after(window, node, from);
    settle(window);
    let now = window.app.motion.now;
    // Other names than those in the last database.
    let tables = many(300).split_off(100);
    block_on(window.update(tables_of(above, Ok(tables))));
    window.app.folds.get_mut(above).expect("it folds").at = now;
    for ms in (from..from + 300).step_by(5) {
        after(window, node, ms);
        settle(window);
    }
}

#[test]
fn a_list_that_arrives_during_a_fold_leaves_the_row_of_the_last_key_in_view() {
    for ms in [15, 40, 80, 130] {
        let (mut window, above, last) = keys_while_the_last_database_opens();
        arrives_during(&mut window, &last, &above, ms);
        let Some(Node::Table(_, _, name)) = window.app.selected.clone() else {
            unreachable!();
        };
        assert_eq!(name, table(11));
        assert!(row_in_view(&mut window, &name), "{ms}");
    }
}

#[test]
fn a_scroll_after_a_key_wins_when_a_list_arrives() {
    // Before the next frame.
    for animate in [false, true] {
        let (mut window, node) = loading_above(&["db_05"]);
        window.app.motion.enabled = animate;
        block_on(window.update(key(Named::ArrowDown)));
        wheel(&mut window, -10_000.0);
        let above = sibling(&node, "db_05");
        block_on(window.update(tables_of(&above, Ok(many(200)))));
        all_folds(&mut window);
        assert_eq!(window.app.nav_view.top, 0.0, "{animate}");
        assert!(row_in_view(&mut window, "db_05"), "{animate}");
    }
    // During a fold, with the wheel and with the scrollbar.
    for drag in [false, true] {
        let (mut window, above, last) = keys_while_the_last_database_opens();
        after(&mut window, &last, 30);
        settle(&mut window);
        assert!(window.app.nav_view.top > 0.0);
        if drag {
            let area = tree_area(&window);
            let x = tree_end(&window) - 3.0;
            window.move_to(Point::new(x, area.y + area.height - 10.0));
            mouse_button(&mut window, mouse::Event::ButtonPressed);
            window.move_to(Point::new(x, 0.0));
        } else {
            wheel(&mut window, -10_000.0);
        }
        arrives_during(&mut window, &last, &above, 40);
        assert_eq!(window.app.nav_view.top, 0.0, "{drag}");
        assert!(row_in_view(&mut window, "db_05"), "{drag}");
    }
}

/// It goes when the wheel turns somewhere else, and that makes iced lay out
/// everything again.
#[test]
fn a_scroll_after_a_key_wins_when_a_tooltip_goes() {
    let (mut window, _, last) = keys_while_the_last_database_opens();
    after(&mut window, &last, 60);
    settle(&mut window);
    let top = window.app.nav_view.top;
    // The icon of the connection has one.
    let shop = window.visible("Shop").expect("the connection");
    window.move_to(Point::new(shop.x - 12.0, shop.center_y()));
    // The mouse is somewhere else when the next event comes.
    window.cursor = mouse::Cursor::Available(Point::new(100.0, 300.0));
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: 50.0 };
    window.send(vec![Event::Mouse(mouse::Event::WheelScrolled { delta })]);
    settle(&mut window);
    assert_eq!(window.app.nav_view.top, top - 50.0);
}

/// A click on a row says nothing about where it has to be.
#[test]
fn a_click_after_a_key_ends_what_the_key_asked_for() {
    let (mut window, _, last) = keys_while_the_last_database_opens();
    after(&mut window, &last, 30);
    settle(&mut window);
    // Only a part of this row is in view, below the connection. What a click on
    // it sends, without a frame at the time of the click: the fold is put off.
    let area = tree_area(&window);
    let row = middle(&mut window, "db_25") - 12.0;
    assert!(row < area.y + 23.0 && row > area.y, "{row}");
    let top = window.app.nav_view.top;
    let _ = window.app.update(Message::Select(sibling(&last, "db_25")));
    for ms in (30..300).step_by(10) {
        after(&mut window, &last, ms);
        settle(&mut window);
        assert_eq!(window.app.nav_view.top, top, "{ms}");
    }
}

/// iced scrolls by whole pixels, and the end can be between two.
#[test]
fn only_the_user_counts_as_one_who_scrolls() {
    let by_user = |m: &Message| matches!(m, Message::NavigatorScrolled(_));
    for part in [0.0, 0.3, 0.5, 0.7] {
        let (mut window, node) = inside_a_database(true);
        window.size.height += part;
        settle(&mut window);
        window.sent.clear();
        click_and_fold(&mut window, "db_10", &node);
        assert!(!window.sent.iter().any(by_user), "{part}");
        wheel(&mut window, 50.0);
        assert!(window.sent.iter().any(by_user), "{part}");
    }
}
