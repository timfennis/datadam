//! Connections: connecting, passwords, the connection dialog and the password
//! prompt.

use super::navigator::Change;
use super::*;

pub fn password_prompt_id() -> Id {
    Id::from("password-prompt")
}

impl App {
    pub(super) fn prompt_input(&mut self, v: String) -> Task<Message> {
        if let Some(p) = &mut self.password_prompt {
            p.input = v;
        }
        Task::none()
    }

    pub(super) fn prompt_submit(&mut self) -> Task<Message> {
        if let Some(p) = self.password_prompt.take() {
            self.focus_below_prompt();
            let id = p.conn;
            let Some(mut cfg) = self.config.get(id).cloned() else {
                return Task::none();
            };
            // Kept for this session only; never written to disk.
            let no_password = p.nothing_saved && p.input.is_empty();
            cfg.password = p.input;
            self.config.upsert(cfg.clone());
            self.hold_view(&Node::Conn(id), Change::Replaced);
            let now = self.motion.now;
            let state = self.conns.entry(id).or_default();
            state.set_status(ConnStatus::Connecting, now);
            self.keep_open(&Node::Conn(id));
            self.log(format!("Connecting to {}…", cfg.display_name()));
            self.send_connect(cfg, false, no_password);
        }
        Task::none()
    }

    pub(super) fn prompt_cancel(&mut self) -> Task<Message> {
        if let Some(p) = self.password_prompt.take() {
            self.focus_below_prompt();
            let state = self.conns.entry(p.conn).or_default();
            let now = self.motion.now;
            state.set_status(ConnStatus::Disconnected, now);
            self.fail_waiting(p.conn, "No password given");
        }
        Task::none()
    }

    /// The question for a password took the focus from what was below it. Gives
    /// it to the field where typing starts there, if there is one.
    fn focus_below_prompt(&mut self) {
        if self.row_editor.is_some() || self.export_dialog.is_some() {
            // No field has the focus when these open either: a click gives it.
            // What is below them gets no keys.
            return;
        }
        let field = match self.active_tab {
            _ if self.dialog.is_some() => name_input_id(),
            Some(tab) if self.active_pane() == ActivePane::Editor => ui::tabs::editor_id(tab),
            _ => return,
        };
        self.tasks.push(operation::focus(field));
    }

    pub(super) fn dialog_message(&mut self, msg: DialogMessage) -> Task<Message> {
        self.handle_dialog(msg);
        Task::none()
    }

    pub fn conn_name(&self, id: ConnId) -> String {
        self.config
            .get(id)
            .map(|c| c.display_name())
            .unwrap_or_else(|| format!("#{id}"))
    }

    /// Goes up when the connection gets settings that need a new session. What
    /// was asked for with another number can be from another server.
    pub(super) fn settings_number(&self, id: ConnId) -> u64 {
        self.settings_changes.get(&id).copied().unwrap_or_default()
    }

    pub fn mode(&self, id: ConnId) -> ConnectionMode {
        self.config.get(id).map(|c| c.mode).unwrap_or_default()
    }

    /// The SQL a connection speaks, from its saved config. When that is gone
    /// nothing can run on it, so the answer no longer matters.
    pub fn dialect(&self, id: ConnId) -> Dialect {
        self.config
            .get(id)
            .map_or(Dialect::MySql, |c| c.driver.dialect())
    }

    /// Which server a connection is to: what it says itself, or until then what
    /// the saved config says.
    pub(super) fn server(&self, id: ConnId) -> DriverKind {
        if let Some(ConnStatus::Connected(info)) = self.conns.get(&id).map(|c| &c.status) {
            return info.flavor;
        }
        let saved = self.config.get(id);
        saved.map_or(DriverKind::MySql, |c| c.driver)
    }

    pub(super) fn save_config(&mut self) {
        if let Err(e) = self.config_store.save(&self.config) {
            self.log(format!("Saving failed: {e:#}"));
        }
    }

    /// Queues a request for the worker; it runs when `update` returns.
    pub(super) fn send(&mut self, req: Request) {
        // What is only known now goes with the answer.
        let sent = self.number(&req).map(Box::new);
        let task = Task::perform(self.worker.run(req), move |response| match &sent {
            Some(sent) => Message::Answered {
                sent: sent.clone(),
                response,
            },
            None => Message::Worker(response),
        });
        self.tasks.push(task);
    }

    /// Sends a request for a connection; connects first if needed.
    pub(super) fn dispatch(&mut self, conn: ConnId, req: Request) {
        let state = self.conns.entry(conn).or_default();
        match state.status {
            ConnStatus::Connected(_) => self.send(req),
            ConnStatus::Connecting => state.pending.push(req),
            ConnStatus::Disconnected | ConnStatus::Failed(_) => {
                state.pending.push(req);
                self.start_connect(conn);
            }
        }
    }

    pub(super) fn start_connect(&mut self, id: ConnId) {
        let Some(cfg) = self.config.get(id).cloned() else {
            return;
        };
        let state = self.conns.entry(id).or_default();
        if matches!(
            state.status,
            ConnStatus::Connecting | ConnStatus::Connected(_)
        ) {
            return;
        }
        if cfg.password.is_empty() && !cfg.save_password {
            let reason = "The password for this connection is not saved.";
            self.ask_password(id, reason.into(), false);
            return;
        }
        self.hold_view(&Node::Conn(id), Change::Replaced);
        let state = self.conns.entry(id).or_default();
        state.set_status(ConnStatus::Connecting, self.motion.now);
        self.keep_open(&Node::Conn(id));
        self.log(format!("Connecting to {}…", cfg.display_name()));
        let from_keychain = cfg.password.is_empty();
        self.send_connect(cfg, from_keychain, false);
    }

    fn send_connect(&mut self, cfg: ConnectionConfig, from_keychain: bool, no_password: bool) {
        let sent = Box::new(cfg.clone());
        let answer = self.worker.run(Request::Connect { cfg, from_keychain });
        self.tasks.push(Task::perform(answer, move |response| {
            Message::ConnectAnswered {
                sent: sent.clone(),
                no_password,
                response,
            }
        }));
    }

    /// Asks for a password, unless that of another connection is being asked
    /// for: what is typed there stays. Returns whether it asks.
    pub(super) fn ask_password(
        &mut self,
        conn: ConnId,
        reason: String,
        nothing_saved: bool,
    ) -> bool {
        if self
            .password_prompt
            .as_ref()
            .is_some_and(|p| p.conn != conn)
        {
            if !self.refused_prompts.contains(&conn) {
                self.refused_prompts.push(conn);
            }
            return false;
        }
        self.password_prompt = Some(PasswordPrompt {
            conn,
            name: self.conn_name(conn),
            reason,
            nothing_saved,
            input: String::new(),
            opened: self.motion.now,
        });
        self.menu = None;
        self.tasks.push(operation::focus(password_prompt_id()));
        self.animate(300);
        true
    }

    /// Disconnects the connections that could not ask for their password. Not
    /// in [`App::ask_password`]: whoever asked for the connection may only
    /// after that note that it waits, and would then wait forever.
    pub(super) fn refuse_prompts(&mut self) {
        for conn in std::mem::take(&mut self.refused_prompts) {
            let now = self.motion.now;
            let state = self.conns.entry(conn).or_default();
            state.set_status(ConnStatus::Disconnected, now);
            let reason = format!(
                "{} is not connected: another password is being asked for. \
                 Nothing was run; connect again.",
                self.conn_name(conn)
            );
            self.log(reason.clone());
            self.fail_waiting(conn, &reason);
        }
    }

    /// Saves a connection's password, or removes it (`None`). An empty one says
    /// that the account has no password.
    pub(super) fn change_password(&mut self, conn: ConnId, password: Option<String>) {
        let number = self.password_changes.entry(conn).or_default();
        *number += 1;
        let number = *number;
        let name = self.conn_name(conn);
        let answer = self.worker.run(Request::SavePassword(conn, password));
        self.tasks.push(Task::perform(answer, move |response| {
            Message::PasswordAnswered {
                number,
                name: name.clone(),
                response,
            }
        }));
    }

    /// Notes whether a connection has no saved password that can be used, also for its settings when they are open.
    pub(super) fn set_password_lost(&mut self, conn: ConnId, lost: bool) {
        if lost {
            self.lost_passwords.insert(conn);
        } else {
            self.lost_passwords.remove(&conn);
        }
        if let Some(dialog) = self.dialog.as_mut().filter(|d| d.cfg.id == conn) {
            dialog.password_lost = lost;
        }
    }

    /// No connection came: nothing that waits for it will be answered. Forgets
    /// the queued requests and tells what was waiting for them why.
    pub(super) fn fail_waiting(&mut self, conn: ConnId, reason: &str) {
        let state = self.conns.entry(conn).or_default();
        state.pending.clear();
        state.fks.forget_loading();
        state.schemas.forget_loading();
        if let Some(peek) = self.fk_peek.as_mut().filter(|p| p.conn == conn) {
            peek.fail_loading(reason);
        }
        self.fail_row_edits(conn, reason);
        self.fail_running_tabs(conn, reason);
        self.fail_row_lookups(conn, reason);
        self.give_up(conn);
    }

    fn fail_row_edits(&mut self, conn: ConnId, err: &str) {
        let now = self.motion.now;
        let on_conn = |tab: TabId| self.tabs.iter().any(|t| t.id == tab && t.conn == conn);
        if self.deleting && self.confirm_delete.as_ref().is_some_and(|d| on_conn(d.0)) {
            self.confirm_delete = None;
            self.deleting = false;
        }
        if let Some(editor) = self.row_editor.as_mut().filter(|e| on_conn(e.tab)) {
            match editor.status {
                Status::Loading => editor.loaded(Err(err.to_string()), now),
                Status::Saving => editor.save_failed(err.to_string(), now),
                Status::LoadFailed(_) | Status::Ready | Status::Failed(_) => {}
            }
        }
    }

    fn fail_running_tabs(&mut self, conn: ConnId, err: &str) {
        let dialect = self.dialect(conn);
        for tab in self.tabs.iter_mut().filter(|t| t.conn == conn) {
            if let TabKind::Data(d) = &mut tab.kind
                && matches!(d.structure, Load::Loading)
            {
                d.structure = Load::Failed(err.to_string());
            }
            match &mut tab.kind {
                TabKind::Sql(SqlTab { query, .. }) | TabKind::Data(DataTab { query, .. })
                    if query.running =>
                {
                    query.running = false;
                    // Those of an earlier run stay, a part of this one does not.
                    let doing = std::mem::take(&mut query.doing);
                    if !matches!(doing, Doing::Run | Doing::Load | Doing::Reload { .. }) {
                        query.set_results(Vec::new());
                    }
                    query.error = Some(Failure::new(dialect, String::new(), err.into()));
                }
                TabKind::Structure(s) => {
                    if matches!(s.structure, Load::Loading) {
                        s.structure = Load::Failed(err.to_string());
                    }
                    if matches!(s.props, Load::Loading) {
                        s.props = Load::Failed(err.to_string());
                    }
                    if s.count == CountState::Counting {
                        s.count = CountState::Failed(err.to_string());
                    }
                }
                _ => {}
            }
        }
    }

    /// Connection for "New SQL editor" from the menu: that of the active tab,
    /// else the first connected one, else the first one in the list.
    pub fn default_conn(&self) -> Option<ConnId> {
        let active = self.active_tab.and_then(|id| self.tab(id)).map(|t| t.conn);
        active
            .or_else(|| {
                self.config
                    .connections
                    .iter()
                    .map(|c| c.id)
                    .find(|id| self.conns.get(id).is_some_and(ConnState::is_connected))
            })
            .or_else(|| self.config.connections.first().map(|c| c.id))
    }

    pub(super) fn open_dialog(&mut self, cfg: ConnectionConfig, is_new: bool) {
        let lost = self.lost_passwords.contains(&cfg.id);
        self.dialog = Some(ConnectionDialog::new(cfg, is_new, lost));
        self.dialog_opened = Some(self.motion.now);
        // Also takes the focus from inputs behind the dialog.
        self.tasks.push(operation::focus(name_input_id()));
        self.animate(300);
    }

    pub(super) fn handle_dialog(&mut self, msg: DialogMessage) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        match dialog.update(msg) {
            DialogAction::None => {}
            DialogAction::Cancel => self.dialog = None,
            DialogAction::Test { cfg, from_keychain } => {
                self.send(Request::TestConnection { cfg, from_keychain })
            }
            DialogAction::Save(saved) => self.save_connection(*saved, false),
        }
    }

    /// Saves the connection dialog after the question about transactions.
    pub(super) fn save_agreed(&mut self) {
        let dialog = self.dialog.as_mut();
        if let Some(DialogAction::Save(saved)) = dialog.map(|d| d.update(DialogMessage::Save)) {
            self.save_connection(*saved, true);
        }
    }

    /// Asks first when that would roll back an open transaction, unless the
    /// user `agreed`. Until then nothing changes, and the dialog stays.
    fn save_connection(&mut self, saved: SavedDialog, agreed: bool) {
        let SavedDialog {
            mut cfg,
            typed,
            was_saving,
        } = saved;
        let id = cfg.id;
        let old = self.config.get(id);
        let session = old.map(|c| c.password.clone());
        let keychain = passwords::on_dialog_saved(&mut cfg, typed, was_saving, session);
        // New settings only apply after reconnecting.
        let new_session = old.is_none_or(|old| cfg.needs_new_session(old));
        let connected = self.conns.get(&id).is_some_and(ConnState::is_connected);
        let disconnects = connected && new_session;
        if disconnects && !agreed && self.ask_before_discard(PendingDiscard::Save(id)) {
            return;
        }
        match keychain {
            KeychainChange::Keep => {}
            KeychainChange::Store(p) => self.change_password(id, Some(p)),
            KeychainChange::Remove => self.change_password(id, None),
        }
        if new_session {
            *self.settings_changes.entry(id).or_default() += 1;
        }
        let name = cfg.display_name();
        self.config.upsert(cfg);
        self.save_config();
        self.dialog = None;
        self.log(format!("Connection {name} saved"));
        self.toast(ToastKind::Success, "Connection saved", name);
        if disconnects {
            self.disconnect(id);
        }
    }
}
