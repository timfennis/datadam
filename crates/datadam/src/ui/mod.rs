//! The view: layout, menu bar, popup menus and the connection dialog.

pub mod anim;
pub mod below;
pub mod caret_popup;
pub mod clause_input;
pub mod completion;
pub mod connection_dialog;
pub mod date_picker;
pub mod driver_icon;
pub mod export_dialog;
pub mod fk_peek;
pub mod focus;
pub mod footer;
pub mod format;
pub mod frozen;
pub mod highlight;
pub mod icon;
pub mod navigator;
pub mod pane_click;
pub mod place;
pub mod query_error;
pub mod results;
pub mod row_editor;
pub mod row_graph;
pub mod row_light;
pub mod rows_at;
pub mod scroll_at;
pub mod sort_icon;
pub mod stays;
pub mod style;
pub mod tab_strip;
pub mod tabs;
pub mod text_width;
pub mod thin_scroll;
pub mod updates;
pub mod widgets;

use std::time::Instant;

use iced::widget::{
    button, center, column, container, float, hover, mouse_area, opaque, pane_grid, pin, row, rule,
    scrollable, space, stack, text,
};
use iced::{Alignment, Element, Fill, Point, Vector};

use crate::app::{
    Action, ActivePane, App, LargeCopy, MainPane, Menu, Message, OpenMenu, PendingDiscard,
    PendingRun, TOAST_EXIT_MS, ThemeChoice, Toast,
};
use crate::ui::driver_icon::driver_icon;
use datadam_core::domain::{ConnectionMode, DriverKind};

const MENU_BAR_HEIGHT: f32 = 32.0;
const MENU_WIDTH: f32 = 260.0;
const MENU_ITEM_HEIGHT: f32 = 30.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let panes = pane_grid(&app.panes, |_pane, kind, _maximized| {
        let body: Element<'_, Message> = match kind {
            MainPane::Navigator => pane_click::pane_click(
                navigator::view(app),
                Message::PaneClicked(ActivePane::Navigator),
            ),
            MainPane::Center => center_pane(app),
            MainPane::Log => log_pane(app),
        };
        let active = kind == &MainPane::Navigator && app.active_pane() == ActivePane::Navigator;
        let mut padding = iced::Padding::new(6.0);
        if kind == &MainPane::Center && !app.tabs.is_empty() {
            // The scrollbar of the tabs is right below the border.
            padding.top = 1.0;
        }
        pane_grid::Content::new(container(body).padding(padding).width(Fill).height(Fill)).style(
            if active {
                style::pane_active
            } else {
                style::pane
            },
        )
    })
    .on_resize(8, Message::PaneResized)
    .spacing(3);

    let mut layers = stack![column![menu_bar(app), updates::strip(app), panes]];
    // Always a layer, even when empty: widget state goes by position, so a
    // toast that comes or goes would reset the focus in an open dialog.
    layers = layers.push(if app.toasts.is_empty() {
        space().into()
    } else {
        toasts(app)
    });
    // Escape closes these from the last to the first: see `App::escape`.
    if let Some(dialog) = &app.dialog {
        let shown = app.motion.progress(app.dialog_opened, 260);
        layers = layers.push(modal(dialog.view(app.motion).map(Message::Dialog), shown));
    }
    if let Some(editor) = &app.row_editor {
        let shown = app.motion.progress(app.row_editor_opened, 260);
        let on = app.tab(editor.tab).map(|t| app.named(t.conn));
        let view = editor.view(
            app.motion,
            on.unwrap_or_default(),
            app.pointer.bounds().height,
        );
        layers = layers.push(modal(view.map(Message::RowEditor), shown));
        if let Some(picker) = editor.picker_view() {
            let shown = app.motion.progress(editor.picker_opened, 260);
            layers = layers.push(modal(picker.map(Message::RowEditor), shown));
        }
    }
    if let Some((dialog, _)) = app.export_source() {
        let shown = app.motion.progress(app.export_opened, 260);
        layers = layers.push(modal(dialog.view().map(Message::Export), shown));
    }
    if let Some(prompt) = &app.password_prompt {
        let shown = app.motion.progress(Some(prompt.opened), 220);
        layers = layers.push(modal(password_prompt(prompt), shown));
    }
    if let Some(asked) = &app.large_copy {
        layers = layers.push(modal(confirm_large_copy(app, asked), 1.0));
    }
    if let Some(run) = &app.confirm_run {
        let shown = app.motion.progress(Some(run.asked), 220);
        layers = layers.push(modal(confirm_run(app, run), shown));
    }
    if let Some((_, key, asked)) = &app.confirm_delete {
        let shown = app.motion.progress(Some(*asked), 220);
        layers = layers.push(modal(confirm_delete(app, key), shown));
    }
    if let Some(peek) = &app.fk_peek {
        layers = layers.push(fk_peek::view(app, peek));
    }
    if let Some(open) = &app.menu {
        layers = layers.push(popup_menu(app, open));
    }
    // Quitting can be asked at any moment, so its question is on top.
    if let Some(what) = app.confirm_discard {
        layers = layers.push(modal(confirm_discard(app, what), 1.0));
    }
    widgets::track_pointer(&app.pointer, layers)
}

const MENU_BAR: [(&str, Menu); 4] = [
    ("File", Menu::File),
    ("SQL", Menu::Sql),
    ("View", Menu::View),
    ("Help", Menu::Help),
];
const MENU_TITLE_WIDTH: f32 = 64.0;

/// Where the menu of the title at `i` in the menu bar opens.
fn below_title(i: usize) -> Point {
    Point::new(4.0 + i as f32 * (MENU_TITLE_WIDTH + 2.0), MENU_BAR_HEIGHT)
}

/// The place in the menu bar of the menu that is open.
fn open_title(app: &App) -> Option<usize> {
    let open = app.menu.as_ref()?;
    MENU_BAR.iter().position(|(_, menu)| *menu == open.menu)
}

/// A press opens a menu, not a click, so that it can also be dragged to an
/// entry. While one is open the mouse only has to come over another title.
fn menu_bar(app: &App) -> Element<'_, Message> {
    let open = open_title(app);
    let titles = row(MENU_BAR.into_iter().enumerate().map(|(i, (label, menu))| {
        let title = |lit| {
            container(text(label))
                .center_x(MENU_TITLE_WIDTH)
                .padding([5, 0])
                .style(style::menu_title(lit))
        };
        let at = below_title(i);
        // While a menu is open only its own title is lit: a key can open
        // another one than that under the mouse.
        let is_open = open == Some(i);
        let title = mouse_area(hover(title(is_open), title(is_open || open.is_none())))
            .on_press(Message::ShowMenuAt(menu.clone(), at));
        match open {
            Some(open) if open != i => {
                let go = Message::MoveToMenu {
                    menu,
                    at,
                    focus: false,
                };
                title.on_enter(go.clone()).on_move(move |_| go.clone())
            }
            _ => title,
        }
        .into()
    }))
    .spacing(2);
    let bar = container(titles)
        .padding([2, 4])
        .height(MENU_BAR_HEIGHT)
        .width(Fill)
        .align_y(Alignment::Center)
        .style(style::bar);
    // An open menu leaves the bar free, so this closes it there.
    let close = open.map(|_| Message::CloseMenu);
    let bar = mouse_area(bar);
    match close {
        Some(close) => bar.on_press(close.clone()).on_right_press(close),
        None => bar,
    }
    .into()
}

fn center_pane(app: &App) -> Element<'_, Message> {
    if app.tabs.is_empty() {
        return tabs::welcome(app.config.connections.is_empty());
    }
    let tabs = app.tabs.iter().map(|tab| {
        // New tabs grow into place.
        let grow = app.motion.progress(Some(tab.opened), 250);
        let label = float(place::tab_button(app, tab)).scale(anim::lerp(0.7, 1.0, grow));
        mouse_area(label)
            .on_middle_press(Message::Do(Action::CloseTab(tab.id)))
            .into()
    });
    let active = app.active_tab.and_then(|id| {
        let at = app.tabs.iter().position(|t| t.id == id)?;
        Some(tab_strip::Active {
            at,
            id,
            shown: app.tab_shown,
        })
    });
    let tab_bar = tab_strip::tab_strip(tabs.collect(), active, app.motion.enabled);

    let (bar, content) = match app.active_tab.and_then(|id| app.tab(id)) {
        Some(tab) => (
            place::bar(app, tab),
            tabs::view(app, tab, app.conns.get(&tab.conn)),
        ),
        None => (space().into(), space().into()),
    };

    column![tab_bar, rule::horizontal(1), bar, content]
        .spacing(6)
        .into()
}

fn log_pane(app: &App) -> Element<'_, Message> {
    let header = row![
        text("Log").font(style::BOLD).size(style::size::HEADING),
        text(format!("{} tab(s)", app.tabs.len()))
            .size(style::size::SMALL)
            .style(style::weak_text),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    // The newest line lights up, so you see that something was logged.
    let flash = 1.0 - app.motion.progress(app.log_at, 1500);
    let last = app.log.len().saturating_sub(1);
    let lines = column(app.log.iter().enumerate().map(|(i, line)| {
        let line = container(text(line).size(style::size::SMALL).font(style::MONO)).width(Fill);
        if i == last && flash > 0.0 {
            line.style(style::flash(flash)).into()
        } else {
            line.into()
        }
    }));
    column![
        header,
        scrollable(lines).anchor_bottom().width(Fill).height(Fill)
    ]
    .spacing(4)
    .into()
}

/// Asks for a password the keychain could not provide.
fn password_prompt(prompt: &crate::app::PasswordPrompt) -> Element<'_, Message> {
    let content = column![
        text(format!("Password for {}", prompt.name))
            .size(style::size::TITLE)
            .font(style::BOLD),
        text(&prompt.reason).style(style::weak_text),
        iced::widget::text_input("Password", &prompt.input)
            .id(crate::app::password_prompt_id())
            .secure(true)
            .on_input(Message::PromptInput)
            .on_submit(Message::PromptSubmit),
        row![
            space().width(Fill),
            button("Connect").on_press(Message::PromptSubmit),
            button("Cancel")
                .style(style::secondary)
                .on_press(Message::PromptCancel),
        ]
        .spacing(8),
    ]
    .spacing(10);
    container(content)
        .padding(16)
        .width(420)
        .style(style::popup)
        .into()
}

/// Asks before a row is deleted.
fn confirm_delete<'a>(app: &'a App, key: &'a datadam_core::domain::RowKey) -> Element<'a, Message> {
    const WIDTH: f32 = 420.0;
    let room = WIDTH - 2.0 * QUESTION_PADDING;
    let limited = |s: &str| place::limited(s, 2, room, style::size::BODY, style::SANS);
    let tab = app
        .confirm_delete
        .as_ref()
        .and_then(|(tab, ..)| app.tab(*tab));
    let sentence = tab.map(|tab| {
        let table = match &tab.kind {
            crate::app::TabKind::Data(d) => format!("{}.{}", d.database, d.table),
            _ => String::new(),
        };
        // In parts, so that a long one does not take the room of the others.
        let before = vec![
            limited(&format!("Row {}", key.label())),
            text("will be deleted from"),
            limited(&table),
            text("on"),
        ];
        place::on_connection(before, app.named(tab.conn), ".", room)
    });
    let cautious = tab.is_some_and(|t| app.mode(t.conn) == ConnectionMode::Cautious);
    let busy = app.deleting;
    let delete_label: Element<'a, Message> = if busy {
        row![anim::spinner(14.0, app.motion), text("Deleting…")]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
    } else {
        text("Delete").into()
    };
    let body = column![
        text("Delete row?")
            .size(style::size::TITLE)
            .font(style::BOLD),
        anim::progress_line(busy, app.motion),
        sentence,
        cautious.then(|| caution_note("This changes data.".into())),
        text("This can't be undone.").style(style::weak_text),
    ]
    .spacing(10);
    let buttons = row![
        space().width(Fill),
        button(delete_label)
            .style(if cautious {
                style::caution_button
            } else {
                button::danger
            })
            .on_press_maybe((!busy).then_some(Message::ConfirmDelete)),
        button("Cancel")
            .style(style::secondary)
            .on_press_maybe((!busy).then_some(Message::CancelDelete)),
    ]
    .spacing(8);
    question(app, body.into(), buttons.into(), WIDTH)
}

const QUESTION_PADDING: f32 = 16.0;

/// A question before data changes. What does not fit in the window scrolls, so
/// the buttons are always in view.
fn question<'a>(
    app: &App,
    body: Element<'a, Message>,
    buttons: Element<'a, Message>,
    width: f32,
) -> Element<'a, Message> {
    // The buttons, the space around them and some of the window around it.
    const BUTTONS: f32 = 100.0;
    let window = app.pointer.bounds().height;
    let body = container(scrollable(body).spacing(8)).max_height((window - BUTTONS).max(BUTTONS));
    container(column![body, buttons].spacing(10))
        .padding(QUESTION_PADDING)
        .width(width)
        .style(style::popup)
        .into()
}

/// An orange "you are about to change data" note.
fn caution_note<'a, M: 'a>(message: String) -> Element<'a, M> {
    container(text(format!("⚠ {message}")))
        .padding(8)
        .width(Fill)
        .style(style::caution_box)
        .into()
}

/// How many writing statements the run confirmation lists.
const CONFIRM_RUN_SHOWN: usize = 5;

/// Asks before SQL runs that changes data on a cautious connection, or that
/// has an `UPDATE` or `DELETE` without a `WHERE` (on any connection).
fn confirm_run<'a>(app: &'a App, run: &'a PendingRun) -> Element<'a, Message> {
    const WIDTH: f32 = 560.0;
    let unbounded = !run.unbounded.is_empty();
    let title = if unbounded {
        "Change every row?"
    } else {
        "Change data?"
    };
    let room = WIDTH - 2.0 * QUESTION_PADDING;
    let mut content = column![
        text(title).size(style::size::TITLE).font(style::BOLD),
        place::on_connection(
            vec![place::limited(
                &app.run_target(run),
                2,
                room,
                style::size::BODY,
                style::SANS,
            )],
            app.named(run.conn),
            "",
            room,
        ),
    ]
    .spacing(10);
    if unbounded {
        let note = match run.unbounded.len() {
            1 => "No WHERE: this statement changes or deletes every row in its table.".to_string(),
            _ => {
                "No WHERE: these statements change or delete every row in their table.".to_string()
            }
        };
        content = content
            .push(caution_note(note))
            .push(statement_list(&run.unbounded));
    }
    // A cautious connection lists the writing statements unless they are all in
    // the list above already. On a normal connection `writes` holds only the
    // unbounded ones.
    if app.mode(run.conn) == ConnectionMode::Cautious {
        content = content.push(caution_note("You are about to change data.".into()));
        if run.writes.len() > run.unbounded.len() {
            let count = match run.writes.len() {
                1 => "This statement may change data:".to_string(),
                n => format!("These {n} statements may change data:"),
            };
            content = content.push(text(count)).push(statement_list(&run.writes));
        }
    }
    let buttons = row![
        space().width(Fill),
        button("Run anyway")
            .style(style::caution_button)
            .on_press(Message::ConfirmRun),
        button("Cancel")
            .style(style::secondary)
            .on_press(Message::CancelRun),
    ]
    .spacing(8);
    question(app, content.into(), buttons.into(), WIDTH)
}

/// SQL statements on one line each, the first `CONFIRM_RUN_SHOWN` of them.
fn statement_list<'a>(statements: &'a [String]) -> Element<'a, Message> {
    let mut list = column![].spacing(4);
    for stmt in statements.iter().take(CONFIRM_RUN_SHOWN) {
        list = list.push(
            text(crate::app::one_line(stmt, 90))
                .font(style::MONO)
                .size(style::size::SMALL),
        );
    }
    if statements.len() > CONFIRM_RUN_SHOWN {
        list = list.push(
            text(format!(
                "… and {} more",
                statements.len() - CONFIRM_RUN_SHOWN
            ))
            .size(style::size::SMALL)
            .style(style::weak_text),
        );
    }
    container(list)
        .padding(8)
        .width(Fill)
        .style(style::pane)
        .into()
}

/// Asks before all rows of a very large table go to the clipboard.
fn confirm_large_copy<'a>(app: &'a App, asked: &LargeCopy) -> Element<'a, Message> {
    const WIDTH: f32 = 560.0;
    let room = WIDTH - 2.0 * QUESTION_PADDING;
    let rows = format::thousands(asked.rows);
    let rows = match asked.filtered {
        true => format!("Up to about {rows} rows of"),
        false => format!("About {rows} rows of"),
    };
    let sentence = app.tab(asked.tab).map(|tab| {
        let table = match &tab.kind {
            crate::app::TabKind::Data(d) => format!("{}.{}", d.database, d.table),
            _ => String::new(),
        };
        let table = place::limited(&table, 2, room, style::size::BODY, style::SANS);
        let before = vec![text(rows), table, text("on")];
        place::on_connection(before, app.named(tab.conn), ".", room)
    });
    let body = column![
        text("Copy all rows?")
            .size(style::size::TITLE)
            .font(style::BOLD),
        sentence,
        text(
            "They all go through the memory of this computer to the clipboard. \
             Export… to a file is lighter."
        ),
    ]
    .spacing(10);
    let buttons = row![
        space().width(Fill),
        focus::button(
            button("Copy all").on_press(Message::ConfirmLargeCopy),
            Some(Message::ConfirmLargeCopy),
        ),
        // Enter by habit must not fill the memory.
        focus::default_button(
            button("Cancel")
                .style(style::secondary)
                .on_press(Message::CancelLargeCopy),
            Message::CancelLargeCopy,
        ),
    ]
    .spacing(8);
    let dialog = question(app, body.into(), buttons.into(), WIDTH);
    focus::question(dialog, app.questions_asked)
}

/// Asks before closing a tab, disconnecting, deleting or changing a connection,
/// quitting or restarting rolls back open transactions.
fn confirm_discard<'a>(app: &'a App, what: PendingDiscard) -> Element<'a, Message> {
    let tabs = app.open_transactions(what);
    let (title, roll_back, action) = match what {
        PendingDiscard::CloseTab(_) => ("Close the tab?", "Roll back and close", "Close"),
        PendingDiscard::Disconnect(_) => ("Disconnect?", "Roll back and disconnect", "Disconnect"),
        PendingDiscard::Delete(_) => ("Delete the connection?", "Roll back and delete", "Delete"),
        PendingDiscard::Save(_) => ("Save the changes?", "Roll back and save", "Save"),
        PendingDiscard::Quit => ("Quit Datadam?", "Roll back and quit", "Quit"),
        PendingDiscard::Restart => ("Restart Datadam?", "Roll back and restart", "Restart"),
    };
    // A name can be one very long word.
    let breaking = |line: String| text(line).wrapping(text::Wrapping::WordOrGlyph);
    let mut body = column![text(title).size(style::size::TITLE).font(style::BOLD)].spacing(10);
    // What happens, where the title does not say it all.
    match what {
        PendingDiscard::Delete(id) => {
            body = body.push(breaking(format!(
                "The connection {} is deleted and its tabs are closed.",
                app.conn_name(id)
            )));
        }
        PendingDiscard::Save(id) => {
            body = body.push(breaking(format!(
                "Saving disconnects from {}: the changes need a new connection.",
                app.conn_name(id)
            )));
        }
        _ => {}
    }
    let note = match tabs.len() {
        // The last one ended while the question was open.
        0 => None,
        1 => Some(
            "A transaction is still open. Its changes are lost unless you commit first.".into(),
        ),
        n => Some(format!(
            "{n} transactions are still open. Their changes are lost unless you commit first."
        )),
    };
    let action = if note.is_some() { roll_back } else { action };
    if let Some(note) = note {
        let mut list = column![].spacing(4);
        for t in tabs.iter().filter_map(|id| app.tab(*id)) {
            let statements = match &t.kind {
                crate::app::TabKind::Sql(s) => s.tx.statements,
                _ => 0,
            };
            let count = match statements {
                1 => "1 statement".to_string(),
                n => format!("{n} statements"),
            };
            let line = format!("{} · {count}", app.tab_label(t));
            list = list.push(breaking(line).size(style::size::SMALL));
        }
        let list = container(list).padding(8).width(Fill).style(style::pane);
        body = body.push(caution_note(note)).push(list);
    }
    let buttons = row![
        space().width(Fill),
        focus::button(
            button(action)
                .style(style::caution_button)
                .on_press(Message::ConfirmDiscard),
            Some(Message::ConfirmDiscard),
        ),
        // Enter by habit must not lose work.
        focus::default_button(
            button("Cancel")
                .style(style::secondary)
                .on_press(Message::CancelDiscard),
            Message::CancelDiscard,
        ),
    ]
    .spacing(8);
    // The body is one child, so that the buttons keep their focus when the
    // warning goes away: widget state goes by position.
    let dialog = container(column![body, buttons].spacing(10))
        .padding(16)
        .width(560)
        .style(style::popup);
    focus::question(dialog, app.questions_asked)
}

/// A dialog over a dimmed backdrop. `shown` (0 → 1) fades the backdrop in
/// and lets the dialog drop into place.
fn modal<'a>(content: Element<'a, Message>, shown: f32) -> Element<'a, Message> {
    let dialog = float(content)
        .scale(anim::lerp(0.94, 1.0, shown))
        .translate(move |_, _| Vector::new(0.0, anim::lerp(-24.0, 0.0, shown)));
    // `opaque` keeps clicks and hovers from reaching the UI behind the dialog,
    // `trap` does the same for keys.
    focus::trap(opaque(center(dialog).style(style::backdrop(shown))))
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

const TOAST_WIDTH: f32 = 340.0;
const TOAST_HEIGHT: f32 = 74.0;
const TOAST_GAP: f32 = 8.0;

/// Toasts stack up from the bottom-right corner. They slide in from the
/// right, show a shrinking countdown bar, and slide out again.
fn toasts(app: &App) -> Element<'_, Message> {
    let bounds = app.pointer.bounds();
    let mut layer = stack![];
    let mut slot = 0.0;
    for toast in app.toasts.iter().rev() {
        let enter = app.motion.progress(Some(toast.born), 300);
        let exit = toast
            .closing
            .map(|c| app.motion.progress(Some(c), TOAST_EXIT_MS))
            .unwrap_or(0.0);
        let shown = (enter * (1.0 - exit)).clamp(0.0, 1.0);
        let x = bounds.width - TOAST_WIDTH - 16.0 + (1.0 - shown) * (TOAST_WIDTH + 24.0);
        let y = bounds.height - 16.0 - (slot + 1.0) * (TOAST_HEIGHT + TOAST_GAP);
        // Toasts above a leaving one slide down smoothly to fill the gap.
        slot += anim::lerp(1.0, 0.0, exit);
        if y < 0.0 {
            break;
        }
        layer = layer.push(pin(toast_card(app, toast, shown)).x(x).y(y));
    }
    layer.into()
}

fn toast_card<'a>(app: &App, toast: &'a Toast, alpha: f32) -> Element<'a, Message> {
    let kind = toast.kind;
    let icon = match kind {
        crate::app::ToastKind::Info => "ℹ",
        crate::app::ToastKind::Success => "✔",
        crate::app::ToastKind::Error => "✖",
    };
    let edge = container(space().width(4).height(Fill))
        .style(move |t| style::strip(style::toast_color(t, kind).scale_alpha(alpha))(t));
    let mut body = column![
        row![
            text(icon)
                .size(style::size::BODY)
                .style(move |t| text::Style {
                    color: Some(style::toast_color(t, kind).scale_alpha(alpha)),
                }),
            text(&toast.title).font(style::BOLD).size(style::size::BODY),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(4)
    .width(Fill);
    if !toast.body.is_empty() {
        body = body.push(
            text(&toast.body)
                .size(style::size::SMALL)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }

    // Countdown: how long the toast stays (frozen when animations are off).
    let left = 1.0
        - app
            .motion
            .now
            .saturating_duration_since(toast.born)
            .as_secs_f32()
            / toast.ttl.as_secs_f32();
    let left = if app.motion.enabled {
        left.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let countdown = row![
        container(space().height(2).width(Fill))
            .width(iced::Length::FillPortion((left * 1000.0) as u16 + 1))
            .style(move |t| style::strip(style::toast_color(t, kind).scale_alpha(0.6 * alpha))(t)),
        space().width(iced::Length::FillPortion(
            ((1.0 - left) * 1000.0) as u16 + 1
        )),
    ];

    let card = container(
        row![
            edge,
            column![container(body).height(Fill).clip(true), countdown]
                .spacing(4)
                .padding([8, 10]),
        ]
        .height(Fill),
    )
    .width(TOAST_WIDTH)
    .height(TOAST_HEIGHT)
    .clip(true)
    .style(style::toast(alpha));

    mouse_area(card)
        .on_press(Message::DismissToast(toast.id))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

// ---------------------------------------------------------------------------
// Popup menus
// ---------------------------------------------------------------------------

enum Item {
    Entry(String, Option<Message>),
    /// An entry that is on or off.
    Check(String, bool, Option<Message>),
    /// A new connection of this type.
    Connection(DriverKind),
    /// Opens another menu next to this one.
    Submenu(String, Menu),
    Separator,
}

impl Item {
    fn height(&self) -> f32 {
        match self {
            Item::Separator => 9.0,
            _ => MENU_ITEM_HEIGHT,
        }
    }
}

fn entry(label: impl Into<String>, message: Message) -> Item {
    Item::Entry(label.into(), Some(message))
}

fn menu_items(app: &App, menu: &Menu) -> Vec<Item> {
    match menu {
        Menu::File => vec![
            Item::Submenu("New connection".into(), Menu::NewConnection),
            Item::Separator,
            entry("Quit", Message::CloseRequested),
        ],
        Menu::Sql => vec![Item::Entry(
            "New SQL editor".into(),
            app.default_conn().map(|conn| {
                Message::Do(Action::OpenSql {
                    conn,
                    database: None,
                    sql: String::new(),
                })
            }),
        )],
        Menu::View => {
            let mut items: Vec<Item> = [
                ("System theme", ThemeChoice::System),
                ("Light theme", ThemeChoice::Light),
                ("Dark theme", ThemeChoice::Dark),
            ]
            .into_iter()
            .map(|(label, choice)| {
                let set = Message::SetTheme(choice);
                Item::Check(label.into(), app.theme == choice, Some(set))
            })
            .collect();
            items.push(Item::Separator);
            items.push(Item::Check(
                "Animations".into(),
                app.motion.enabled,
                Some(Message::ToggleAnimations),
            ));
            items.push(Item::Check(
                "Monospaced table font".into(),
                app.mono_grid,
                Some(Message::ToggleMonoGrid),
            ));
            items
        }
        Menu::Help => updates::help_menu(app),
        Menu::NewConnection => DriverKind::ALL.into_iter().map(Item::Connection).collect(),
        Menu::Conn(id) => {
            let id = *id;
            let connected = app.conns.get(&id).is_some_and(|s| s.is_connected());
            let mut items = vec![
                entry(
                    "New SQL editor",
                    Message::Do(Action::OpenSql {
                        conn: id,
                        database: None,
                        sql: String::new(),
                    }),
                ),
                Item::Separator,
            ];
            if connected {
                items.push(entry("Refresh", Message::Do(Action::RefreshDatabases(id))));
                items.push(entry("Disconnect", Message::Do(Action::Disconnect(id))));
            } else {
                items.push(entry("Connect", Message::Do(Action::Connect(id))));
            }
            items.push(Item::Separator);
            items.push(entry("Edit…", Message::Do(Action::EditConnection(id))));
            items.push(entry("Delete", Message::Do(Action::DeleteConnection(id))));
            items
        }
        Menu::Db(conn, db) => vec![
            entry(
                "New SQL editor",
                Message::Do(Action::OpenSql {
                    conn: *conn,
                    database: Some(db.clone()),
                    sql: String::new(),
                }),
            ),
            entry(
                "Refresh tables",
                Message::Do(Action::LoadTables(*conn, db.clone())),
            ),
            entry(
                "Copy name",
                Message::Copy(db.clone(), format!("Database name {db}")),
            ),
        ],
        Menu::Table(conn, db, table) => vec![
            entry(
                "View data",
                Message::Do(Action::OpenData {
                    conn: *conn,
                    database: db.clone(),
                    table: table.clone(),
                }),
            ),
            entry(
                "Structure",
                Message::Do(Action::OpenStructure {
                    conn: *conn,
                    database: db.clone(),
                    table: table.clone(),
                }),
            ),
            entry(
                "SELECT in SQL editor",
                Message::Do(Action::OpenSql {
                    conn: *conn,
                    database: Some(db.clone()),
                    sql: format!(
                        "SELECT *\nFROM {}\nLIMIT 100;",
                        app.dialect(*conn).quote_ident(table)
                    ),
                }),
            ),
            entry(
                "Copy name",
                Message::Copy(table.clone(), format!("Table name {table}")),
            ),
        ],
        Menu::Value(value) => vec![entry(
            "Copy value",
            Message::Copy(value.clone(), "Cell value".into()),
        )],
        Menu::Cell { tab, row, col } => {
            let Some((value, row_tsv)) = app.cell_texts(*tab, *row, *col) else {
                return Vec::new();
            };
            let mut items = vec![
                entry("Copy value", Message::Copy(value, "Cell value".into())),
                entry(
                    "Copy row (TSV)",
                    Message::Copy(row_tsv, "Row as TSV".into()),
                ),
                entry("Copy all (TSV with header)", Message::CopyResult(*tab)),
                entry("Export…", Message::OpenExport(*tab)),
            ];
            if let Some((link, _)) = app.cell_key(*tab, *row, *col) {
                items.insert(
                    0,
                    entry(
                        format!("Show referenced row ({})", link.fk.ref_table),
                        Message::PeekCell {
                            tab: *tab,
                            row: *row,
                            col: *col,
                        },
                    ),
                );
            }
            if app
                .selection_block(*tab)
                .is_some_and(|b| b.rows.len() * b.cols.len() > 1)
            {
                items.insert(1, entry("Copy selection (TSV)", Message::CopySelection));
            }
            if app.data_tab(*tab).is_some() {
                let show = Message::Do(Action::ShowRelations(*tab, *row));
                items.extend([Item::Separator, entry("Show relations", show)]);
            }
            if app.can_change_rows(*tab) {
                items.extend([
                    Item::Separator,
                    entry("Edit row…", Message::Do(Action::EditRow(*tab, *row))),
                    entry(
                        "Duplicate row…",
                        Message::Do(Action::DuplicateRow(*tab, *row)),
                    ),
                    entry("Delete row", Message::Do(Action::DeleteRow(*tab, *row))),
                ]);
            }
            items
        }
    }
}

fn popup_menu<'a>(app: &'a App, open: &'a OpenMenu) -> Element<'a, Message> {
    let items = menu_items(app, &open.menu);
    if items.is_empty() {
        return space().into();
    }
    // Keep the menu inside the window.
    let bounds = app.pointer.bounds();
    let x = open.at.x.min(bounds.width - MENU_WIDTH - 4.0).max(0.0);
    let y = menu_top(open.at.y, &items, bounds.height);

    // Left and Right go to the menus next to this one in the menu bar.
    let title = open_title(app);
    let beside = title.map(|i| {
        let to = |i: usize| {
            let i = i % MENU_BAR.len();
            Message::MoveToMenu {
                menu: MENU_BAR[i].1.clone(),
                at: below_title(i),
                focus: true,
            }
        };
        focus::Beside {
            left: to(i + MENU_BAR.len() - 1),
            right: to(i + 1),
        }
    });

    // Every submenu has a layer, open or not, so that none gets the focus of
    // another: widget state goes by position.
    let mut submenus = Vec::new();
    let mut top = y;
    for item in &items {
        if let Item::Submenu(_, menu) = item {
            submenus.push(match open.submenu.as_ref().filter(|s| s.menu == *menu) {
                Some(sub) => {
                    let items = menu_items(app, menu);
                    // On the right, or on the left when only that has room.
                    let left = x - MENU_WIDTH;
                    let right = x + MENU_WIDTH;
                    let x = if right + MENU_WIDTH > bounds.width && left >= 0.0 {
                        left
                    } else {
                        right.min(bounds.width - MENU_WIDTH).max(0.0)
                    };
                    let y = menu_top(top, &items, bounds.height);
                    let list = MenuList {
                        focus: sub.focus,
                        is_submenu: true,
                        beside: beside.clone(),
                        ..MenuList::default()
                    };
                    let list = menu_list(items, list);
                    menu_box(app, list, Point::new(x, y), sub.opened)
                }
                None => space().into(),
            });
        }
        top += item.height();
    }
    let list = MenuList {
        opened: open.submenu.as_ref().map(|s| &s.menu),
        over_other: open.over.is_some(),
        focus: open.focus,
        is_submenu: false,
        beside,
        number: title.map_or(0, |i| i as u64 + 1),
    };
    let menu = menu_box(app, menu_list(items, list), Point::new(x, y), open.opened);
    // The menu bar stays free, to go to another menu with the mouse.
    let free = title.map_or(0.0, |_| MENU_BAR_HEIGHT);
    menu_layer(free, std::iter::once(menu).chain(submenus))
}

/// Where the top of a menu goes, so that it stays inside the window.
fn menu_top(wanted: f32, items: &[Item], window: f32) -> f32 {
    let height: f32 = items.iter().map(Item::height).sum::<f32>() + 10.0;
    wanted.min(window - height - 4.0).max(0.0)
}

/// The panel of a menu, which pops open: it grows from 96% and drops a few
/// pixels.
fn menu_box<'a>(
    app: &App,
    list: Element<'a, Message>,
    at: Point,
    opened: Instant,
) -> Element<'a, Message> {
    let menu = container(list)
        .padding(4)
        .width(MENU_WIDTH)
        .style(style::popup);
    // `opaque`: a click on a separator or on an entry that can't be chosen
    // does nothing, instead of closing the menu.
    let menu = opaque(menu);
    let shown = app.motion.progress(Some(opened), 160);
    let menu = float(menu)
        .scale(anim::lerp(0.96, 1.0, shown))
        .translate(move |_, _| Vector::new(0.0, anim::lerp(-8.0, 0.0, shown)));
    pin(menu).x(at.x).y(at.y).into()
}

/// Puts a popup menu and its submenus over the rest of the UI; a click next
/// to them closes them. The mouse still reaches the top `free` pixels.
fn menu_layer<'a>(
    free: f32,
    menus: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let below = mouse_area(space().width(Fill).height(Fill))
        .on_press(Message::CloseMenu)
        .on_right_press(Message::CloseMenu);
    let below = column![space().height(free), below];
    focus::trap(stack(std::iter::once(below.into()).chain(menus)))
}

/// What a list of menu entries has to know besides its entries.
#[derive(Default)]
struct MenuList<'a> {
    /// The submenu that is open next to it.
    opened: Option<&'a Menu>,
    /// The mouse is on an entry that does not lead to a submenu.
    over_other: bool,
    /// Opened with the keyboard.
    focus: bool,
    is_submenu: bool,
    beside: Option<focus::Beside<Message>>,
    /// Which menu of the menu bar it is.
    number: u64,
}

/// The entries of a popup menu; the arrow keys and Enter work too.
fn menu_list<'a>(items: Vec<Item>, this: MenuList<'_>) -> Element<'a, Message> {
    let opened = this.opened;
    // With a check mark somewhere, every entry leaves room for one, so that
    // the labels line up.
    let marks = items.iter().any(|i| matches!(i, Item::Check(..)));
    let in_submenu = opened.is_some();
    let has_submenu = items.iter().any(|i| matches!(i, Item::Submenu(..)));
    // Next to a submenu's entry, the others tell when the mouse is on them.
    let tell = |index| has_submenu.then_some(index);
    // Only the first entry that can be chosen starts with the focus.
    let mut focus = this.focus;
    let list = column((0..).zip(items).map(|(index, item)| match item {
        Item::Entry(label, message) => {
            let first = message.is_some() && std::mem::take(&mut focus);
            let label = mark(marks.then_some(false), label);
            menu_entry(label, message, first, in_submenu, tell(index))
        }
        Item::Check(label, on, message) => {
            let first = message.is_some() && std::mem::take(&mut focus);
            menu_entry(
                mark(Some(on), label),
                message,
                first,
                in_submenu,
                tell(index),
            )
        }
        Item::Connection(kind) => {
            let label = row![driver_icon(kind), text(kind.label())]
                .spacing(8)
                .align_y(Alignment::Center);
            let message = Message::Do(Action::NewConnection(kind));
            let first = std::mem::take(&mut focus);
            menu_entry(label.into(), Some(message), first, in_submenu, tell(index))
        }
        Item::Submenu(label, menu) => {
            let lit = opened == Some(&menu) && !this.over_other;
            let first = std::mem::take(&mut focus);
            submenu_entry(
                mark(marks.then_some(false), label),
                menu,
                lit,
                first,
                in_submenu,
            )
        }
        Item::Separator => container(rule::horizontal(1)).padding([4, 4]).into(),
    }));
    let back = this.is_submenu.then_some(Message::CloseSubmenu);
    focus::menu(list, back, this.beside, this.number)
}

/// The label of a menu entry. `on`: whether there is a check mark, or `None`
/// for no room for one.
fn mark<'a>(on: Option<bool>, label: String) -> Element<'a, Message> {
    let mark = on.map(|on| text(if on { "✔" } else { "" }).width(18));
    row![mark, text(label)].into()
}

fn menu_button<'a>(label: Element<'a, Message>) -> button::Button<'a, Message> {
    button(container(label).center_y(Fill))
        .width(Fill)
        .height(MENU_ITEM_HEIGHT)
        .padding([0, 10])
        .style(style::flat)
}

/// An entry that sends `message`. With `tell_over` it also tells, as the entry
/// with that index, when the mouse is on it.
fn menu_entry<'a>(
    label: Element<'a, Message>,
    message: Option<Message>,
    starts_focused: bool,
    in_submenu: bool,
    tell_over: Option<usize>,
) -> Element<'a, Message> {
    let entry = menu_button(label).on_press_maybe(message.clone());
    match message {
        Some(m) => {
            let entry = match tell_over {
                Some(index) => mouse_area(entry)
                    .on_enter(Message::OverMenuEntry { index, on: true })
                    .on_exit(Message::OverMenuEntry { index, on: false })
                    .into(),
                None => Element::from(entry),
            };
            focus::entry(entry, m, starts_focused, in_submenu)
        }
        None => entry.into(),
    }
}

/// An entry that opens `menu`, also when the mouse comes over it. With `lit` it
/// is lit without the mouse on it: that menu is open, and the mouse is not on
/// another entry next to this one.
fn submenu_entry<'a>(
    label: Element<'a, Message>,
    menu: Menu,
    lit: bool,
    starts_focused: bool,
    in_submenu: bool,
) -> Element<'a, Message> {
    let open = |focus| Message::OpenSubmenu {
        menu: menu.clone(),
        focus,
    };
    let arrow = anim::arrow(0.0);
    let label = row![label, space().width(Fill), arrow].align_y(Alignment::Center);
    let entry = menu_button(label.into())
        .style(move |theme, status| {
            let status = if lit { button::Status::Hovered } else { status };
            style::flat(theme, status)
        })
        .on_press(open(false));
    // Moving counts too: the mouse can be on it already when a key closes the
    // submenu, or opens this menu.
    let over = Message::HoverSubmenu(menu.clone());
    let entry = mouse_area(entry)
        .on_enter(over.clone())
        .on_move(move |_| over.clone());
    focus::submenu_entry(entry, open(true), starts_focused, in_submenu)
}

#[cfg(test)]
mod tests {
    use iced::keyboard::key::Named;
    use iced_test::simulator;

    use super::*;

    /// The messages a menu with a disabled first entry sends for these keys.
    fn menu_keys(keys: &[Named]) -> Vec<Message> {
        let items = vec![
            Item::Entry("Disabled".into(), None),
            entry(
                "MySQL",
                Message::Do(Action::NewConnection(DriverKind::MySql)),
            ),
            Item::Separator,
            entry(
                "MariaDB",
                Message::Do(Action::NewConnection(DriverKind::MariaDb)),
            ),
        ];
        let mut ui = simulator(menu_list(items, MenuList::default()));
        for key in keys {
            ui.tap_key(*key);
        }
        ui.into_messages().collect()
    }

    #[test]
    fn arrow_down_and_enter_choose_the_first_enabled_menu_entry() {
        assert!(matches!(
            menu_keys(&[Named::ArrowDown, Named::Enter])[..],
            [Message::Do(Action::NewConnection(DriverKind::MySql))]
        ));
    }

    /// What Enter, Space and a letter send when `top` covers a connection dialog.
    fn keys_over_a_dialog(top: Element<'_, Message>) -> Vec<Message> {
        let dialog = connection_dialog::ConnectionDialog::new(
            datadam_core::domain::ConnectionConfig::new(DriverKind::MySql),
            true,
            false,
        );
        let below = modal(
            dialog.view(anim::Motion::new(false)).map(Message::Dialog),
            1.0,
        );
        let mut ui = simulator(stack![below, top]);
        ui.tap_key(Named::Enter);
        ui.tap_key(Named::Tab);
        ui.typewrite("a");
        ui.into_messages().collect()
    }

    #[test]
    fn keys_do_not_reach_a_dialog_below_the_password_prompt() {
        let prompt = crate::app::PasswordPrompt {
            conn: 1,
            name: "prod".into(),
            reason: String::new(),
            nothing_saved: false,
            input: String::new(),
            opened: std::time::Instant::now(),
        };
        let sent = keys_over_a_dialog(modal(password_prompt(&prompt), 1.0));
        assert!(
            !sent.iter().any(|m| matches!(m, Message::Dialog(_))),
            "{sent:?}"
        );
    }

    #[test]
    fn keys_do_not_reach_what_is_below_a_menu() {
        let menu = menu_list(
            vec![entry("Quit", Message::CloseRequested)],
            MenuList::default(),
        );
        let sent = keys_over_a_dialog(menu_layer(0.0, [menu]));
        assert!(sent.is_empty(), "{sent:?}");
    }

    #[test]
    fn keys_do_not_reach_what_is_below_a_foreign_key_window() {
        let sent = keys_over_a_dialog(fk_peek::layer(text("row")));
        assert!(sent.is_empty(), "{sent:?}");
    }

    #[test]
    fn arrow_up_wraps_to_the_last_menu_entry() {
        assert!(matches!(
            menu_keys(&[Named::ArrowUp, Named::Enter])[..],
            [Message::Do(Action::NewConnection(DriverKind::MariaDb))]
        ));
    }
}
