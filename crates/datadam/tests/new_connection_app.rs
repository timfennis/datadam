//! Every way to make a new connection offers every type of server.

mod window;

use datadam::app::{Action, App, Menu, Message};
use datadam::ui::connection_dialog::{DialogMessage, TestState};
use datadam::ui::icon::Icon;
use datadam_core::domain::{ConnectionConfig, ConnectionMode, DriverKind};
use iced::keyboard::key::Named;
use iced::{Event, Point, Rectangle, Size, mouse};
use iced_test::selector::Candidate;
use window::Window;

/// Without animations: a dialog that is still moving in would miss a click.
fn app() -> App {
    let mut app = App::new(datadam_core::testing::ports());
    app.motion.enabled = false;
    app
}

/// Clicks `label` in a window of this size and handles what it sends.
fn click(app: &mut App, size: (f32, f32), label: &str) {
    let mut ui = iced_test::Simulator::with_size(datadam::ui::style::settings(), size, app.view());
    ui.click(label)
        .unwrap_or_else(|e| panic!("{label} at {size:?}: {e}"));
    let messages: Vec<Message> = ui.into_messages().collect();
    for message in messages {
        let _ = app.update(message);
    }
}

const WINDOW: (f32, f32) = (1280.0, 800.0);
/// The smallest window `main.rs` allows.
const SMALLEST: (f32, f32) = (800.0, 500.0);

#[test]
fn the_welcome_screen_offers_every_type_in_any_window() {
    for size in [WINDOW, SMALLEST] {
        for kind in DriverKind::ALL {
            let label = format!("New {} connection", kind.label());
            let mut app = app();
            let mut ui =
                iced_test::Simulator::with_size(datadam::ui::style::settings(), size, app.view());
            let target = ui.find(label.as_str()).expect("a button");
            let (all, seen) = (target.bounds(), target.visible_bounds());
            drop(ui);
            let seen = seen.expect("on screen");
            assert!(
                (all.width - seen.width).abs() < 0.1 && (all.height - seen.height).abs() < 0.1,
                "{label} is cut off at {size:?}: {all:?}, visible {seen:?}"
            );
            // One line: the label is not squeezed.
            assert!(all.height < 30.0, "{label} wraps at {size:?}: {all:?}");
            click(&mut app, size, &label);
            assert_eq!(app.dialog.as_ref().expect("dialog").cfg.driver, kind);
        }
    }
}

/// With the File menu open.
fn file() -> Window {
    let mut window = Window::new(app(), WINDOW);
    window.click("File");
    window
}

/// What only a menu for new connections has.
trait NewConnection {
    fn has_ring(&mut self, label: &str, x: f32) -> bool;
    fn is_lit(&mut self, label: &str) -> bool;
    fn submenu_is_open(&self) -> bool;
    fn new_connection(&self) -> Option<DriverKind>;
}

impl NewConnection for Window {
    /// Whether the menu entry with this label, in a menu that starts at `x`,
    /// has the focus ring: looks for its colour at the right edge.
    fn has_ring(&mut self, label: &str, x: f32) -> bool {
        let y = self.bounds(label).expect("the entry").center_y() as usize;
        let theme = iced::Theme::Light;
        let pixels = self.pixels(&theme, 1.0);
        let ring = theme.palette().primary.into_rgba8();
        (0..6).any(|dx| {
            let pixel = pixels.at(x as usize + 255 + dx, y);
            (0..3).all(|i| pixel[i].abs_diff(ring[i]) < 40)
        })
    }

    /// Whether the menu entry with this label is lit: looks just left of the
    /// label for another colour than that of the menu.
    fn is_lit(&mut self, label: &str) -> bool {
        let label = self.bounds(label).expect("the entry");
        let theme = iced::Theme::Light;
        let pixels = self.pixels(&theme, 1.0);
        let menu = theme.extended_palette().background.base.color.into_rgba8();
        let pixel = pixels.at(label.x as usize - 5, label.center_y() as usize);
        (0..3).any(|i| pixel[i].abs_diff(menu[i]) > 4)
    }

    fn submenu_is_open(&self) -> bool {
        let shown = DriverKind::ALL.map(|kind| self.shows(kind.label()));
        assert!(shown.iter().all(|s| *s == shown[0]), "{shown:?}");
        shown[0]
    }

    fn new_connection(&self) -> Option<DriverKind> {
        self.app.dialog.as_ref().map(|d| d.cfg.driver)
    }
}

#[test]
fn the_file_menu_offers_every_type_in_a_submenu() {
    for kind in DriverKind::ALL {
        let mut window = file();
        assert!(!window.submenu_is_open());
        window.hover("New connection");
        assert!(window.submenu_is_open());
        window.click(kind.label());
        assert_eq!(window.new_connection(), Some(kind));
        assert!(window.app.menu.is_none());
    }
}

#[test]
fn the_plus_opens_the_list_of_types() {
    for kind in DriverKind::ALL {
        let mut window = Window::new(app(), WINDOW);
        window.click("+");
        assert!(window.submenu_is_open());
        assert!(!window.shows("New connection"));
        window.click(kind.label());
        assert_eq!(window.new_connection(), Some(kind));
    }
}

#[test]
fn a_click_opens_the_submenu_too() {
    let mut window = file();
    window.click("New connection");
    assert!(window.submenu_is_open());
    // Closed with the keyboard, while the mouse is still on it.
    window.key(Named::ArrowLeft);
    assert!(!window.submenu_is_open());
    window.click("New connection");
    assert!(window.submenu_is_open());
}

#[test]
fn passing_over_quit_keeps_the_submenu_open() {
    let mut window = file();
    window.hover("New connection");
    window.hover("Quit");
    assert!(window.submenu_is_open());
    window.click("PostgreSQL");
    assert_eq!(window.new_connection(), Some(DriverKind::Postgres));
}

#[test]
fn only_the_entry_under_the_mouse_is_lit() {
    let mut window = file();
    let lit = |window: &mut Window| ["New connection", "Quit"].map(|label| window.is_lit(label));
    assert_eq!(lit(&mut window), [false, false]);
    for _ in 0..2 {
        window.hover("New connection");
        assert_eq!(lit(&mut window), [true, false]);
        window.hover("Quit");
        assert_eq!(lit(&mut window), [false, true]);
        // In the submenu, the entry that leads to it is lit.
        window.hover("PostgreSQL");
        assert_eq!(lit(&mut window), [true, false]);
        window.hover("Quit");
    }
}

#[test]
fn a_click_next_to_the_submenu_closes_everything() {
    let mut window = file();
    window.hover("New connection");
    window.move_to(Point::new(1000.0, 700.0));
    assert!(window.submenu_is_open());
    window.send(iced_test::simulator::click().collect());
    assert!(window.app.menu.is_none());
    assert!(!window.submenu_is_open());
}

#[test]
fn the_keyboard_opens_the_submenu_and_chooses() {
    for open in [Named::Enter, Named::ArrowRight] {
        for (downs, kind) in DriverKind::ALL.into_iter().enumerate() {
            let mut window = file();
            window.key(Named::ArrowDown);
            window.key(open);
            assert!(window.submenu_is_open(), "{open:?}");
            // The first type has the focus already.
            for _ in 0..downs {
                window.key(Named::ArrowDown);
            }
            window.key(Named::Enter);
            assert_eq!(window.new_connection(), Some(kind), "{open:?}");
        }
    }
}

#[test]
fn left_closes_only_the_submenu_and_goes_back_to_its_entry() {
    let mut window = file();
    window.key(Named::ArrowDown);
    window.key(Named::ArrowRight);
    window.key(Named::ArrowDown);
    window.key(Named::ArrowLeft);
    assert!(!window.submenu_is_open());
    assert!(window.shows("Quit"));
    // Right opens it at the top again.
    window.key(Named::ArrowRight);
    assert!(window.submenu_is_open());
    window.key(Named::Enter);
    assert_eq!(window.new_connection(), Some(DriverKind::MySql));
}

#[test]
fn the_keyboard_goes_on_in_a_submenu_the_mouse_opened() {
    for enter in [Named::ArrowRight, Named::Enter, Named::ArrowDown] {
        let mut window = file();
        window.hover("New connection");
        window.key(enter);
        assert_eq!(window.new_connection(), None, "{enter:?}");
        window.key(Named::Enter);
        assert_eq!(
            window.new_connection(),
            Some(DriverKind::MySql),
            "{enter:?}"
        );
    }
}

#[test]
fn escape_closes_the_whole_menu() {
    let mut window = file();
    window.hover("New connection");
    let _ = window.app.update(Message::Escape);
    assert!(window.app.menu.is_none());
    assert!(!window.shows("Quit") && !window.submenu_is_open());
}

#[test]
fn the_submenu_stays_inside_the_window() {
    // Where the menu opens, and whether its submenu is then on the left.
    let corners = [
        (WINDOW, Point::new(0.0, 32.0), false),
        (WINDOW, Point::new(1270.0, 32.0), true),
        (WINDOW, Point::new(1270.0, 790.0), true),
        (SMALLEST, Point::new(0.0, 490.0), false),
        (SMALLEST, Point::new(790.0, 490.0), true),
    ];
    for (size, at, left) in corners {
        let mut window = Window::new(app(), size);
        let _ = window.app.update(Message::ShowMenuAt(Menu::File, at));
        window.hover("New connection");
        let entry = window.bounds("New connection").unwrap();
        for kind in DriverKind::ALL {
            let label = window
                .bounds(kind.label())
                .unwrap_or_else(|| panic!("no {kind:?} at {at:?} in {size:?}, entry {entry:?}"));
            assert_eq!(label.x < entry.x, left, "{kind:?} at {at:?}: {label:?}");
            assert!(
                label.x >= 0.0
                    && label.x + label.width <= size.0
                    && label.y >= 0.0
                    && label.y + label.height <= size.1,
                "{kind:?} at {at:?}: {label:?}"
            );
            // It does not cover the menu it belongs to.
            assert!(!label.intersects(&entry));
        }
        window.click("PostgreSQL");
        assert_eq!(window.new_connection(), Some(DriverKind::Postgres));
    }
}

const ICONS: [(DriverKind, Icon); 3] = [
    (DriverKind::MySql, Icon::MySql),
    (DriverKind::MariaDb, Icon::MariaDb),
    (DriverKind::Postgres, Icon::Postgres),
];

#[test]
fn the_navigator_shows_the_type_as_an_icon() {
    for (kind, icon) in ICONS {
        let mut app = app();
        let mut connection = ConnectionConfig::new(kind);
        connection.name = "shop".into();
        app.config.upsert(connection);
        let mut window = Window::new(app, WINDOW);
        for (_, other) in ICONS {
            let found = window.with_id(other.id());
            assert_eq!(found.is_some(), other == icon, "{kind:?}: {other:?}");
        }
        assert!(!window.shows(kind.label()));
        // It is really drawn, in its own colour.
        let bounds = window.with_id(icon.id()).unwrap();
        for theme in [iced::Theme::Light, iced::Theme::Dark] {
            let pixels = window.pixels(&theme, 2.0).part(bounds);
            let drawn = count(&pixels, icon.color(&theme));
            assert!(drawn > 50, "{icon:?}, {theme}: {drawn}");
        }
    }
}

/// How many pixels have about this colour.
fn count(pixels: &[[u8; 3]], color: iced::Color) -> usize {
    let color = color.into_rgba8();
    let near = |p: &&[u8; 3]| (0..3).all(|i| p[i].abs_diff(color[i]) < 8);
    pixels.iter().filter(near).count()
}

/// Its strong background would hide the colours of the icons.
#[test]
fn an_icon_on_a_primary_button_has_the_colour_of_its_text() {
    let mut window = Window::new(app(), WINDOW);
    for theme in [iced::Theme::Light, iced::Theme::Dark] {
        let text = theme.extended_palette().primary.base.text;
        let pixels = window.pixels(&theme, 2.0);
        for (_, icon) in ICONS {
            let bounds = window.with_id(icon.id()).expect("the icon");
            let drawn = count(&pixels.part(bounds), text);
            assert!(drawn > 50, "{icon:?}, {theme}: {drawn}");
        }
    }
}

/// The button of the chosen type is a primary one.
#[test]
fn the_icon_of_the_chosen_type_has_the_colour_of_its_text() {
    for (kind, icon) in ICONS {
        let mut app = app();
        let _ = app.update(Message::Do(Action::NewConnection(kind)));
        let mut window = Window::new(app, WINDOW);
        for theme in [iced::Theme::Light, iced::Theme::Dark] {
            let text = theme.extended_palette().primary.base.text;
            let pixels = window.pixels(&theme, 2.0);
            for (_, other) in ICONS {
                // The last one: the welcome screen behind the form has them too.
                let found = window.select(move |candidate| match candidate {
                    Candidate::Container { id, bounds, .. } => {
                        (id == Some(&other.id())).then_some(bounds)
                    }
                    _ => None,
                });
                let bounds = *found.last().expect("the icon");
                let color = if other == icon {
                    text
                } else {
                    other.color(&theme)
                };
                let drawn = count(&pixels.part(bounds), color);
                assert!(drawn > 50, "{kind:?}: {other:?}, {theme}: {drawn}");
            }
        }
    }
}

#[test]
fn a_long_name_stays_on_its_row_and_keeps_the_mark_visible() {
    let names = [
        "orders@db-eu.example.org",
        "Shop production EU west 1",
        "Shop production EU west 1, the replica for the monthly reports",
    ];
    for size in [WINDOW, SMALLEST] {
        for name in names {
            for (mode, mark) in [
                (ConnectionMode::Normal, None),
                (ConnectionMode::Cautious, Some("⚠")),
                (ConnectionMode::ReadOnly, Some("🔒")),
            ] {
                let mut app = app();
                let mut connection = ConnectionConfig::new(DriverKind::Postgres);
                connection.name = name.into();
                connection.mode = mode;
                app.config.upsert(connection);
                // Where it does not fit, both ends stay.
                let window = Window::new(app, size);
                let texts = window.texts();
                let app = window.app;
                let (start, end) = (&name[..2], &name[name.len() - 2..]);
                let shown = |t: &&String| t.starts_with(start) && t.ends_with(end);
                let shown = texts.iter().find(shown).expect("the name").clone();
                assert!(shown == name || shown.contains('…'), "{shown}");
                let settings = datadam::ui::style::settings();
                let mut ui = iced_test::Simulator::with_size(settings, size, app.view());
                let shown = ui.find(shown.as_str()).expect("the name");
                let seen = shown.visible_bounds().expect("the name is on screen");
                let shown = shown.bounds();
                assert!(
                    (shown.width - seen.width).abs() < 0.1,
                    "{shown:?}, {seen:?}"
                );
                // A row is 24 high; two lines do not fit.
                assert!(shown.height < 24.0, "{name} at {size:?}: {shown:?}");
                let Some(mark) = mark else { continue };
                let mark = ui.find(mark).expect("the mark");
                let (all, seen) = (mark.bounds(), mark.visible_bounds());
                let seen = seen.expect("the mark is on screen");
                // Without an emoji font the mark is a box less than 8 wide.
                assert!(all.width > 4.0 && (all.width - seen.width).abs() < 0.1);
                assert!(all.x + all.width <= shown.x, "{name} at {size:?}");
            }
        }
    }
}

/// The part of the window where a menu is that opened at `at`, without its
/// round corner.
fn menu_at(at: Point) -> Rectangle {
    Rectangle::new(at + iced::Vector::new(6.0, 6.0), Size::new(200.0, 80.0))
}

/// Whether the menu under the mouse looks the same once the mouse has left the
/// window, which closes every tooltip.
fn nothing_covers_the_menu(window: &mut Window) -> bool {
    let theme = iced::Theme::Light;
    let menu = menu_at(window.cursor.position().expect("the mouse"));
    let with_mouse = window.pixels(&theme, 1.0).part(menu);
    window.cursor = mouse::Cursor::Unavailable;
    window.send(vec![Event::Mouse(mouse::Event::CursorLeft)]);
    window.pixels(&theme, 1.0).part(menu) == with_mouse
}

/// A window with one connection, with every mark that has a tooltip.
fn with_connection(mode: ConnectionMode) -> Window {
    let mut app = app();
    let mut connection = ConnectionConfig::new(DriverKind::Postgres);
    connection.name = "Shop".into();
    connection.mode = mode;
    app.config.upsert(connection);
    Window::new(app, WINDOW)
}

#[test]
fn no_tooltip_covers_an_open_menu() {
    let marks = [
        ("+", ConnectionMode::Normal),
        ("[Postgres]", ConnectionMode::Normal),
        ("⚠", ConnectionMode::Cautious),
        ("🔒", ConnectionMode::ReadOnly),
    ];
    let hover = |window: &mut Window, mark: &str| match mark {
        "[Postgres]" => {
            let icon = window.with_id(Icon::Postgres.id()).expect("the icon");
            window.move_to(icon.center());
        }
        _ => window.hover(mark),
    };
    for (mark, mode) in marks {
        let mut window = with_connection(mode);
        hover(&mut window, mark);
        assert!(!nothing_covers_the_menu(&mut window), "{mark}: no tooltip");

        // By mouse, and then on with the keyboard.
        for keys in [0, 1] {
            hover(&mut window, mark);
            let button = match mark {
                "+" => mouse::Button::Left,
                _ => mouse::Button::Right,
            };
            window.send(vec![
                Event::Mouse(mouse::Event::ButtonPressed(button)),
                Event::Mouse(mouse::Event::ButtonReleased(button)),
            ]);
            assert!(window.app.menu.is_some(), "{mark}");
            for _ in 0..keys {
                window.key(Named::ArrowDown);
            }
            assert!(nothing_covers_the_menu(&mut window), "{mark}, {keys} keys");
            let _ = window.app.update(Message::Escape);
        }

        // Without the menu it is back.
        hover(&mut window, mark);
        assert!(!nothing_covers_the_menu(&mut window), "{mark}: not back");
    }
}

#[test]
fn only_the_submenu_shows_the_focus_while_it_is_open() {
    let mut window = file();
    window.key(Named::ArrowDown);
    window.key(Named::ArrowDown);
    assert!(window.has_ring("Quit", 4.0));
    window.hover("New connection");
    window.key(Named::Enter);
    assert!(window.has_ring("MySQL", 264.0));
    assert!(!window.has_ring("Quit", 4.0));
    // Back in the File menu the ring is there again.
    window.key(Named::ArrowLeft);
    assert!(window.has_ring("Quit", 4.0));
}

#[test]
fn the_dialog_switches_to_postgres() {
    let mut app = app();
    click(&mut app, WINDOW, "New MySQL connection");
    click(&mut app, WINDOW, "PostgreSQL");
    let cfg = &app.dialog.as_ref().expect("dialog").cfg;
    assert_eq!(cfg.driver, DriverKind::Postgres);
    assert_eq!(cfg.user, "postgres");
}

/// In the smallest window the form scrolls, and its buttons stay.
#[test]
fn the_dialog_fits_in_the_smallest_window() {
    let mut window = Window::new(app(), SMALLEST);
    let new = Action::NewConnection(DriverKind::Postgres);
    let _ = window.app.update(Message::Do(new));
    for message in [
        DialogMessage::Host("db.example.com".into()),
        DialogMessage::UseTls(true),
        DialogMessage::AcceptInvalidCerts(true),
    ] {
        let _ = window.app.update(Message::Dialog(message));
    }
    let dialog = window.app.dialog.as_mut().unwrap();
    dialog.test = TestState::Failed("No route to host. ".repeat(40));
    let inside = |r: Rectangle| r.y >= 0.0 && r.y + r.height <= SMALLEST.1;
    for label in ["New connection", "Test connection", "Save", "Cancel"] {
        let seen = window
            .visible(label)
            .unwrap_or_else(|| panic!("no {label}"));
        assert!(inside(seen) && seen.height > 10.0, "{label}: {seen:?}");
    }
    assert!(window.visible("Cautious").is_none());
    // The last stop before the buttons.
    for _ in 0..11 {
        window.key(Named::Tab);
    }
    assert!(window.visible("Cautious").is_some_and(inside));
}
