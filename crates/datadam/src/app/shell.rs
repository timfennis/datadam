//! The window around the work: view, subscriptions, animation, toasts, the log,
//! menus, the clipboard and quitting.

use iced::Font;

use super::*;
use crate::ui::style;

/// The largest part of the width for the navigator. In the smallest window the
/// tabs then keep 200 points.
const NAVIGATOR_MAX: f32 = 0.75;

impl App {
    pub(super) fn on_frame(&mut self) -> Task<Message> {
        self.expire_toasts();
        let motion = self.motion;
        for query in self.tabs.iter_mut().filter_map(|t| t.kind.query_mut()) {
            query.tick_export(motion);
        }
        self.show_first_rows()
    }

    pub(super) fn dismiss_toast(&mut self, id: u64) -> Task<Message> {
        if let Some(t) = self.toasts.iter_mut().find(|t| t.id == id) {
            t.closing.get_or_insert(self.motion.now);
        }
        self.expire_toasts();
        Task::none()
    }

    pub(super) fn toggle_animations(&mut self) -> Task<Message> {
        self.motion.enabled = !self.motion.enabled;
        let state = if self.motion.enabled { "on" } else { "off" };
        self.toast(ToastKind::Info, format!("Animations {state}"), "");
        self.save_settings();
        Task::none()
    }

    /// Closes the window on top: the last one that [`ui::view`] draws. One that
    /// is busy stays, and so does what is below it.
    pub(super) fn escape(&mut self) -> Task<Message> {
        if self.completion.is_some() {
            self.dismiss_completion();
        } else if self.confirm_discard.is_some() {
            self.confirm_discard = None;
        } else if self.menu.is_some() {
            self.menu = None;
        } else if self.fk_peek.is_some() {
            self.fk_peek = None;
        } else if self.confirm_delete.is_some() {
            if !self.deleting {
                self.confirm_delete = None;
            }
        } else if self.confirm_run.is_some() {
            self.confirm_run = None;
        } else if self.large_copy.is_some() {
            self.large_copy = None;
        } else if self.password_prompt.is_some() {
            return self.prompt_cancel();
        } else if self.export_dialog.is_some() {
            self.export_dialog = None;
        } else if let Some(editor) = &mut self.row_editor {
            // The date picker closes first; the dialog stays.
            if !editor.close_picker() && !matches!(editor.status, Status::Saving) {
                self.row_editor = None;
            }
        } else if self.dialog.is_some() {
            self.dialog = None;
        } else if self.active_pane() == ActivePane::Grid
            && let Some(q) = self.active_query_mut()
        {
            q.selection = None;
        } else if self.active_pane() == ActivePane::Drawing {
            self.leave_drawing();
        } else if self.pane == ActivePane::Navigator && !self.nav_filter.is_empty() {
            // Not `active_pane`: that is the navigator too while a field in a tab
            // without rows has the focus.
            return self.clear_filter();
        }
        Task::none()
    }

    pub(super) fn show_menu(&mut self, menu: Menu) -> Task<Message> {
        self.fk_peek = None;
        if let Menu::Table(conn, db, table) = &menu {
            self.selected = Some(Node::Table(*conn, db.clone(), table.clone()));
        }
        // Right-click outside the selection selects that cell instead.
        if let Menu::Cell { tab, row, col } = menu
            && self
                .selection_block(tab)
                .is_none_or(|b| !b.contains(row, col))
            && let Some(q) = self.tab_mut(tab).and_then(|t| t.kind.query_mut())
        {
            q.selection = Some(GridSelection {
                anchor: (row, col),
                focus: (row, col),
                dragging: false,
            });
        }
        let at = self.pointer.position();
        self.open_menu(menu, at);
        Task::none()
    }

    pub(super) fn show_menu_at(&mut self, menu: Menu, at: Point) -> Task<Message> {
        if self.menu.as_ref().is_some_and(|open| open.menu == menu) {
            return self.close_menu();
        }
        self.open_menu(menu, at);
        Task::none()
    }

    pub(super) fn move_to_menu(&mut self, menu: Menu, at: Point, focus: bool) -> Task<Message> {
        if let Some(open) = &mut self.menu
            && open.menu != menu
        {
            // It does not pop open again: `opened` stays.
            open.menu = menu;
            open.at = at;
            open.focus = focus;
            open.submenu = None;
            open.over = None;
            open.resting = focus.then(|| self.pointer.position());
        }
        Task::none()
    }

    pub(super) fn close_menu(&mut self) -> Task<Message> {
        self.menu = None;
        Task::none()
    }

    pub(super) fn open_submenu(&mut self, menu: Menu, focus: bool) -> Task<Message> {
        if let Some(open) = &mut self.menu
            && open.submenu.as_ref().is_none_or(|sub| sub.menu != menu)
        {
            open.submenu = Some(OpenSubmenu {
                menu,
                focus,
                opened: self.motion.now,
            });
            self.animate(200);
        }
        Task::none()
    }

    pub(super) fn hover_submenu(&mut self, menu: Menu) -> Task<Message> {
        let at = self.pointer.position();
        if self.menu.as_ref().is_some_and(|m| m.resting == Some(at)) {
            return Task::none();
        }
        self.open_submenu(menu, false)
    }

    pub(super) fn close_submenu(&mut self) -> Task<Message> {
        if let Some(open) = &mut self.menu {
            open.submenu = None;
        }
        Task::none()
    }

    pub(super) fn over_menu_entry(&mut self, index: usize, on: bool) -> Task<Message> {
        if let Some(open) = &mut self.menu {
            if on {
                open.over = Some(index);
            } else if open.over == Some(index) {
                // Otherwise the mouse is on another entry already.
                open.over = None;
            }
        }
        Task::none()
    }

    pub(super) fn set_theme(&mut self, theme: ThemeChoice) -> Task<Message> {
        self.theme = theme;
        self.save_settings();
        Task::none()
    }

    pub(super) fn toggle_mono_grid(&mut self) -> Task<Message> {
        self.mono_grid = !self.mono_grid;
        self.save_settings();
        Task::none()
    }

    /// Keeps the user's choices for the next start.
    pub(super) fn save_settings(&mut self) {
        let settings = Settings {
            updates: self.updates.updater.settings().clone(),
            view: ViewSettings {
                theme: self.theme,
                mono_grid: self.mono_grid,
                animations: self.motion.enabled,
            },
        };
        match self.settings_store.save(&settings) {
            Ok(None) => {}
            Ok(Some(kept)) => {
                self.log(format!(
                    "The settings that could not be read are kept as {kept}"
                ));
            }
            Err(e) => self.log(format!("Saving the settings failed: {e}")),
        }
    }

    /// Once, at the start.
    pub(super) fn say_settings_problem(&mut self, problem: &SettingsProblem) {
        let (title, body) = match problem {
            SettingsProblem::Unreadable(why) => {
                self.log(format!("The settings could not be read: {why}"));
                // More than two lines would be cut off.
                let body = "Standard settings are used, also for updates. Your old file is kept \
                            when you change one.";
                ("Your settings could not be read", body.to_string())
            }
            SettingsProblem::Values(names) => {
                let names = names.join(", ");
                let body = format!("Datadam uses the standard value for: {names}.");
                self.log(format!("Not understood in the settings: {names}"));
                ("Not all settings could be read", body)
            }
        };
        self.toast(ToastKind::Error, title, body);
    }

    /// The font of a result.
    pub(crate) fn grid_font(&self) -> Font {
        if self.mono_grid {
            style::MONO
        } else {
            style::SANS
        }
    }

    pub(super) fn resize_panes(&mut self, e: pane_grid::ResizeEvent) -> Task<Message> {
        // The bar above a tab needs room for the name and the mode.
        let beside = matches!(self.panes.layout(),
            pane_grid::Node::Split { id, .. } if *id == e.split);
        let ratio = if beside {
            e.ratio.min(NAVIGATOR_MAX)
        } else {
            e.ratio
        };
        self.panes.resize(e.split, ratio);
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        ui::view(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::close_requests().map(|_| Message::CloseRequested),
            event::listen_with(shortcut),
        ];
        #[cfg(target_os = "macos")]
        subs.push(Subscription::run(crate::platform::quit_requests).map(Message::QuitRequested));
        subs.extend(self.updates.subscription());
        let waiting = self.is_busy() || !self.toasts.is_empty();
        if self.motion.enabled && (waiting || self.motion.now < self.animate_until) {
            // Draw every frame while something moves.
            subs.push(window::frames().map(Message::Frame));
        } else if waiting {
            // Still update elapsed times and expire toasts, just less often.
            subs.push(iced::time::every(Duration::from_millis(200)).map(Message::Frame));
        }
        Subscription::batch(subs)
    }

    /// Something is waiting for the worker (spinners need frames).
    pub(super) fn is_busy(&self) -> bool {
        self.tabs.iter().any(|t| t.kind.is_busy())
            || self.conns.values().any(ConnState::is_busy)
            || self
                .dialog
                .as_ref()
                .is_some_and(|d| matches!(d.test, TestState::Running))
            || self.updates.is_busy()
            || self.completion.as_ref().is_some_and(|c| c.loading)
    }

    /// Keeps frames coming for a one-shot animation of `ms` milliseconds.
    pub(super) fn animate(&mut self, ms: u64) {
        let until = self.motion.now + Duration::from_millis(ms);
        self.animate_until = self.animate_until.max(until);
    }

    pub(super) fn toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        body: impl Into<String>,
    ) {
        let mut body: String = body.into();
        if body.chars().count() > 220 {
            body = body.chars().take(220).collect::<String>() + "…";
        }
        let ttl = match kind {
            ToastKind::Error => Duration::from_secs(8),
            _ => Duration::from_millis(3500),
        };
        self.toasts.push(Toast {
            id: self.next_toast_id,
            kind,
            title: title.into(),
            body,
            born: self.motion.now,
            ttl,
            closing: None,
        });
        self.next_toast_id += 1;
        // Too many: let the oldest one leave.
        let open: Vec<usize> = (0..self.toasts.len())
            .filter(|&i| self.toasts[i].closing.is_none())
            .collect();
        if open.len() > MAX_TOASTS {
            self.toasts[open[0]].closing = Some(self.motion.now);
        }
    }

    /// Starts the exit of expired toasts and drops the ones that are gone.
    pub(super) fn expire_toasts(&mut self) {
        let now = self.motion.now;
        for t in &mut self.toasts {
            if t.closing.is_none() && now.saturating_duration_since(t.born) >= t.ttl {
                t.closing = Some(now);
            }
        }
        let exit = Duration::from_millis(TOAST_EXIT_MS);
        let animated = self.motion.enabled;
        self.toasts.retain(|t| match t.closing {
            Some(c) => animated && now.saturating_duration_since(c) < exit,
            None => true,
        });
    }

    pub(super) fn log(&mut self, msg: impl Into<String>) {
        self.log_at = Some(self.motion.now);
        self.animate(1500);
        self.log.push(msg.into());
        if self.log.len() > MAX_LOG {
            self.log.remove(0);
        }
    }

    pub(super) fn open_menu(&mut self, menu: Menu, at: Point) {
        self.menu = Some(OpenMenu {
            menu,
            at,
            opened: self.motion.now,
            focus: false,
            submenu: None,
            over: None,
            resting: None,
        });
        self.animate(200);
    }

    pub(super) fn copy(&mut self, text: String, what: &str) -> Task<Message> {
        self.copied_elsewhere();
        self.copied_to_clipboard(what, text.chars().count());
        iced::clipboard::write(text)
    }

    pub(super) fn copied_to_clipboard(&mut self, what: &str, chars: usize) {
        self.toast(
            ToastKind::Info,
            "Copied to clipboard",
            format!("{what} · {chars} characters"),
        );
    }

    /// Quits, after asking when that would roll back open transactions.
    pub(super) fn request_quit(&mut self) -> Task<Message> {
        if self.quitting || self.ask_before_discard(PendingDiscard::Quit) {
            return Task::none();
        }
        self.quit()
    }

    /// Like the close button, but Datadam may be hidden, minimized or behind
    /// other windows, where nobody would see the question.
    pub(super) fn system_quit(&mut self, logout: Option<Logout>) -> Task<Message> {
        if logout.is_some() {
            self.logout = logout;
        }
        let quit = self.request_quit();
        if self.confirm_discard != Some(PendingDiscard::Quit) {
            return quit;
        }
        crate::platform::come_forward();
        window::latest().and_then(|id| window::minimize(id, false))
    }

    /// Cancels a waiting logout once nothing here leads to quitting any more,
    /// however the question went away.
    pub(super) fn release_logout(&mut self) {
        if !self.quitting
            && self.confirm_discard != Some(PendingDiscard::Quit)
            && let Some(logout) = self.logout.take()
        {
            logout.answer(false);
        }
    }

    /// Disconnects everything and installs a version that waits, then quits.
    /// Nothing that fails here stops the quitting.
    pub(super) fn quit(&mut self) -> Task<Message> {
        self.quitting = true;
        let install = self.finish_updates();
        let ids: Vec<ConnId> = self.conns.keys().copied().collect();
        let closing = ids
            .into_iter()
            .map(Request::Disconnect)
            .chain(install)
            .map(|req| Task::future(self.worker.run(req)).discard());
        Task::batch(closing).chain(Task::done(Message::Exit))
    }

    /// The end. For a logout macOS ends the app itself: that is how it knows
    /// that it can go on.
    pub(super) fn exit(&mut self) -> Task<Message> {
        match self.logout.take() {
            Some(logout) => {
                logout.answer(true);
                Task::none()
            }
            None => iced::exit(),
        }
    }
}
