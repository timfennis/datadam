//! Worker responses: what the app does when a request comes back.

use super::navigator::Change;
use super::*;
use crate::ui::format::thousands;
use datadam_core::domain::RowEdit;

impl App {
    /// Whether the app would read SQL in another dialect than the server that
    /// answered: its type was changed while it was connecting.
    fn speaks_another_dialect(&self, id: ConnId, info: &ServerInfo) -> bool {
        self.config
            .get(id)
            .is_some_and(|cfg| cfg.driver.dialect() != info.flavor.dialect())
    }

    /// The table and the connection of a change of a row. Its tab can be closed
    /// by the time of the answer, or another one in front.
    pub(super) fn edit_label(&self, conn: ConnId, edit: &RowEdit) -> String {
        let (database, table) = edit.table();
        self.label(&format!("{database}.{table}"), conn)
    }

    /// `label` is as it was called when it was sent: that can be another server
    /// by now.
    pub(super) fn edit_done(
        &mut self,
        label: &str,
        tab: TabId,
        edit: &RowEdit,
        result: Result<u64, String>,
    ) {
        let now = self.motion.now;
        let was_delete = matches!(edit, RowEdit::Delete { .. });
        // The one that asked can be closed, and another one opened.
        let saving = |e: &&mut RowEditor| e.tab == tab && matches!(e.status, Status::Saving);
        match result {
            Ok(_) => {
                let summary = edit.describe();
                self.log(format!("[{label}] {summary}"));
                if was_delete {
                    self.confirm_delete = None;
                    self.deleting = false;
                } else if self.row_editor.as_mut().filter(saving).is_some() {
                    self.row_editor = None;
                }
                self.toast(ToastKind::Success, "Saved", format!("{label}: {summary}"));
                self.refresh_rows(tab);
            }
            Err(e) => {
                let what = if was_delete {
                    "Delete failed"
                } else {
                    "Saving failed"
                };
                self.log(format!("[{label}] {what}: {e}"));
                if was_delete {
                    self.confirm_delete = None;
                    self.deleting = false;
                }
                match self.row_editor.as_mut().filter(saving) {
                    Some(editor) if !was_delete => editor.save_failed(e, now),
                    _ => self.toast(ToastKind::Error, what, format!("{label}: {e}")),
                }
            }
        }
        self.animate(900);
    }

    /// Uses a new connection only when it was made with the settings that are
    /// saved now: they can change, or go, while it is connecting.
    pub(super) fn connect_answered(
        &mut self,
        sent: &ConnectionConfig,
        no_password: bool,
        response: Response,
    ) -> Task<Message> {
        let id = sent.id;
        let connected = match &response {
            Response::Connected(_, Ok(info)) => Some(info),
            _ => None,
        };
        let Some(saved) = self.config.get(id) else {
            // Deleted: nobody waits for it, or wants to hear about it.
            return match connected {
                Some(_) => Task::future(self.worker.run(Request::Disconnect(id))).discard(),
                None => Task::none(),
            };
        };
        // A password that was typed and saved in the meantime is one of them.
        let outdated = saved.needs_new_session(sent);
        let changed = || {
            format!(
                "The settings of {} changed while it was connecting. \
                 Nothing was run; connect again.",
                self.conn_name(id)
            )
        };
        let usable = connected.is_some_and(|info| !self.speaks_another_dialect(id, info));
        if outdated && usable {
            self.refuse_connection(id, changed());
            return Task::none();
        }
        if outdated && matches!(&response, Response::NeedPassword(..)) {
            self.ignore_need(id, changed());
            return Task::none();
        }
        if usable && no_password && saved.save_password {
            self.change_password(id, Some(String::new()));
        }
        self.on_response(response)
    }

    /// The password for older settings could not be read, which says nothing
    /// about the ones saved now. Asking for it here would send what is typed,
    /// and the SQL that waits, to another server. Only a connection that still
    /// waits for the answer has to hear it: after a Disconnect there can be a
    /// newer one.
    fn ignore_need(&mut self, id: ConnId, reason: String) {
        let now = self.motion.now;
        let state = self.conns.entry(id).or_default();
        if !matches!(state.status, ConnStatus::Connecting) {
            return;
        }
        state.set_status(ConnStatus::Disconnected, now);
        self.not_connected(id, reason);
    }

    /// Says why there is no connection, also to what waits for it.
    fn not_connected(&mut self, id: ConnId, reason: String) {
        self.log(reason.clone());
        self.toast(ToastKind::Error, "Not connected", reason.clone());
        self.animate(900);
        self.fail_waiting(id, &reason);
    }

    /// A password was saved or removed, or not. When the same connection's
    /// password was changed again since, or removed because it was deleted,
    /// only that answer counts.
    pub(super) fn password_answered(
        &mut self,
        number: u64,
        asked_as: String,
        response: Response,
    ) -> Task<Message> {
        let (Response::PasswordSaved(id, _) | Response::PasswordRemoved(id, _)) = response else {
            return Task::none();
        };
        if self.password_changes.get(&id) != Some(&number) {
            return Task::none();
        }
        let name = self.config.get(id).map_or(asked_as, |c| c.display_name());
        match response {
            Response::PasswordSaved(_, Err(e)) => {
                self.set_password_lost(id, true);
                self.log(format!("Password for {name} not saved: {e}"));
                self.toast(
                    ToastKind::Error,
                    "Password not saved",
                    format!("{e}. It is kept for this session only."),
                );
            }
            // What is stored is still there and can be used.
            Response::PasswordRemoved(_, Err(e)) => {
                self.log(format!(
                    "The saved password of {name} could not be removed: {e}"
                ));
                self.toast(
                    ToastKind::Error,
                    "The saved password could not be removed",
                    format!("{name}: {e}"),
                );
            }
            _ => self.set_password_lost(id, false),
        }
        Task::none()
    }

    /// A connection is closed, with all that ran on it or was asked of it.
    pub(super) fn disconnected(&mut self, id: ConnId) {
        for tab in self.tabs.iter_mut().filter(|t| t.conn == id) {
            if let TabKind::Data(d) = &mut tab.kind {
                d.loads.again = None;
                if d.query.running && matches!(d.query.doing, Doing::Reload { .. }) {
                    // What was asked for does not come: the fields say more
                    // than the rows.
                    d.loads.asked = d.loads.shown.clone();
                }
            }
            // The rows in view stay.
            if let Some(q) = tab.kind.query_mut()
                && q.running
                && matches!(
                    q.doing,
                    Doing::Reload { .. } | Doing::More | Doing::Export(_)
                )
            {
                q.running = false;
                q.doing = Doing::Run;
            }
        }
        self.fail_waiting(id, "The connection was closed; connect again");
        self.end_transactions_of(id);
        let name = self.conn_name(id);
        self.log(format!("Disconnected from {name}"));
        self.toast(ToastKind::Info, "Disconnected", name);
        self.hold_view(&Node::Conn(id), Change::Replaced);
        let state = self.conns.entry(id).or_default();
        *state = ConnState {
            round: state.round + 1,
            ..ConnState::default()
        };
        let other = |n: &Node| match n {
            Node::Conn(c) | Node::Db(c, _) | Node::Table(c, ..) => *c != id,
        };
        self.expanded.retain(other);
        self.filter_folded.retain(other);
        self.filter_opened.retain(other);
        self.folds.retain(|n, _| other(n));
    }

    fn refuse_dialect(&mut self, id: ConnId, info: &ServerInfo) {
        let name = self.conn_name(id);
        let set_to = self.config.get(id).map_or("", |c| c.driver.label());
        let reason = format!(
            "{name} is set to {set_to}, but a {} server answered. Nothing was run; connect again.",
            info.flavor.label()
        );
        self.refuse_connection(id, reason);
    }

    /// Drops a connection the app must not use. It stays "connecting" until it
    /// is closed, so nothing is sent to it and no new connection crosses the
    /// closing of this one.
    fn refuse_connection(&mut self, id: ConnId, reason: String) {
        let now = self.motion.now;
        let state = self.conns.entry(id).or_default();
        // It can be something else after a Disconnect.
        state.set_status(ConnStatus::Connecting, now);
        self.not_connected(id, reason);
        self.send(Request::Disconnect(id));
    }

    pub(super) fn on_response(&mut self, resp: Response) -> Task<Message> {
        if let Response::UpdateRelaunched(result) = resp {
            return self.update_relaunched(result);
        }
        self.handle_response(resp);
        Task::none()
    }

    pub(super) fn handle_response(&mut self, resp: Response) {
        match resp {
            Response::UpdateChecked(result) => self.update_checked(result),
            Response::UpdatePrepared(result) => self.update_prepared(result),
            Response::UpdateInstalled(result) => self.update_installed(result),
            Response::UpdateCleanedUp => self.update_cleaned_up(),
            // Can quit the app: see `on_response`.
            Response::UpdateRelaunched(_) => {}
            Response::ForeignKeys {
                conn,
                round,
                database,
                result,
            } => {
                if let Err(e) = &result {
                    self.log(format!("Loading foreign keys of {database} failed: {e}"));
                }
                if let Some(state) = self.conns.get_mut(&conn)
                    && state.round == round
                {
                    state.fks.loaded(database, result);
                }
            }
            Response::SchemaLoaded {
                conn,
                round,
                database,
                result,
            } => self.names_loaded(conn, round, &database, result),
            Response::RowLookup {
                conn,
                tab,
                round,
                lookup,
                answer,
            } => self.row_lookup_answered(conn, tab, round, lookup, answer),
            Response::Referenced(id, result) => {
                if let Some(peek) = &mut self.fk_peek {
                    peek.loaded(id, result);
                    self.animate(300);
                }
            }
            Response::Connected(id, Ok(info)) if self.speaks_another_dialect(id, &info) => {
                self.refuse_dialect(id, &info);
            }
            Response::Connected(id, Ok(info)) => {
                let name = self.conn_name(id);
                self.log(format!("Connected to {name} ({})", info.label()));
                if let Some(cfg) = self.config.get(id)
                    && cfg.driver != info.flavor
                {
                    let msg = format!(
                        "Note: {name} is configured as {} but the server is {}",
                        cfg.driver.label(),
                        info.flavor.label()
                    );
                    self.log(msg);
                }
                self.toast(
                    ToastKind::Success,
                    "Connected",
                    format!("{name} · {}", info.label()),
                );
                let now = self.motion.now;
                let state = self.conns.entry(id).or_default();
                state.set_status(ConnStatus::Connected(info), now);
                state.databases = Load::Loading;
                let pending = std::mem::take(&mut state.pending);
                self.send(Request::ListDatabases(id));
                for req in pending {
                    self.send(req);
                }
                self.load_names_for_tabs(id);
            }
            Response::NeedPassword(id, error) => {
                self.hold_view(&Node::Conn(id), Change::Replaced);
                let reason = error.to_string();
                let now = self.motion.now;
                let state = self.conns.entry(id).or_default();
                state.set_status(ConnStatus::Disconnected, now);
                if error.is_certain() {
                    self.set_password_lost(id, true);
                }
                let asked = self.ask_password(
                    id,
                    format!("{reason}. The password is kept for this session only."),
                    error.is_certain(),
                );
                self.log(if asked {
                    format!("{reason}; asking for the password")
                } else {
                    format!("{}: {reason}", self.conn_name(id))
                });
            }
            // These need more than the answer: see `password_answered`.
            Response::PasswordSaved(..) | Response::PasswordRemoved(..) => {}
            Response::Connected(id, Err(e)) => {
                let name = self.conn_name(id);
                self.log(format!("Connecting to {name} failed: {e}"));
                self.toast(
                    ToastKind::Error,
                    format!("Could not connect to {name}"),
                    e.clone(),
                );
                self.animate(900);
                self.hold_view(&Node::Conn(id), Change::Arrives);
                let now = self.motion.now;
                let state = self.conns.entry(id).or_default();
                state.set_status(ConnStatus::Failed(e.clone()), now);
                self.fail_waiting(id, &e);
            }
            Response::TransactionEnded {
                tab,
                commit,
                result,
                in_transaction,
                lost_session,
            } => {
                self.transaction_ended(tab, commit, result, in_transaction, lost_session);
            }
            Response::SessionClosed(_) => {}
            // A connection that was refused, which kept a newer one away.
            Response::Disconnected(id) => self.disconnected(id),
            Response::TestResult(result) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.tested_at = Some(self.motion.now);
                    self.animate_until = self
                        .animate_until
                        .max(self.motion.now + Duration::from_millis(600));
                    dialog.test = match result {
                        Ok(info) => TestState::Ok(info.label()),
                        Err(e) => TestState::Failed(e),
                    };
                }
            }
            Response::Databases(id, result) => {
                if let Err(e) = &result {
                    self.log(format!("Loading databases failed: {e}"));
                    self.toast(ToastKind::Error, "Loading databases failed", e.clone());
                }
                match result {
                    Ok(names) => self.list_arrives(Node::Conn(id), |app| {
                        app.conns.entry(id).or_default().databases = Load::Ready(names);
                        app.keep_open(&Node::Conn(id));
                    }),
                    Err(e) => {
                        self.hold_view(&Node::Conn(id), Change::Arrives);
                        let now = self.motion.now;
                        let state = self.conns.entry(id).or_default();
                        state.databases = Load::Failed(e);
                        state.databases_failed = Some(now);
                        self.animate(600);
                    }
                }
                self.refresh_completion(id);
            }
            Response::Tables(id, db, result) => {
                if let Err(e) = &result {
                    self.log(format!("Loading tables of {db} failed: {e}"));
                    self.toast(
                        ToastKind::Error,
                        format!("Loading tables of {db} failed"),
                        e.clone(),
                    );
                }
                match result {
                    Ok(tables) => self.list_arrives(Node::Db(id, db.clone()), |app| {
                        app.filter_list(id, &db, &tables);
                        let state = app.conns.entry(id).or_default();
                        state.tables.insert(db.clone(), Load::Ready(tables));
                        app.keep_open(&Node::Db(id, db));
                    }),
                    Err(e) => {
                        self.hold_view(&Node::Db(id, db.clone()), Change::Arrives);
                        let now = self.motion.now;
                        let state = self.conns.entry(id).or_default();
                        state.tables_failed.insert(db.clone(), now);
                        state.tables.insert(db, Load::Failed(e));
                        self.animate(600);
                    }
                }
            }
            Response::TableProps(tab, result) => {
                if let Some(t) = self.tab_mut(tab)
                    && let TabKind::Structure(s) = &mut t.kind
                {
                    s.props = match result {
                        Ok(p) => Load::Ready(*p),
                        Err(e) => Load::Failed(e),
                    };
                }
            }
            Response::RowCount(tab, result) => {
                if let Some(t) = self.tab_mut(tab)
                    && let TabKind::Structure(s) = &mut t.kind
                {
                    s.count = match result {
                        Ok(rows) => CountState::Done {
                            rows,
                            at: jiff::ZonedDateTime::now().strftime("%H:%M").to_string(),
                        },
                        Err(e) => CountState::Failed(e),
                    };
                }
                self.animate(600);
            }
            Response::Structure(tab, result) => {
                let now = self.motion.now;
                let active = self.active_tab == Some(tab);
                let label = self.tab(tab).map(|t| self.tab_label(t));
                let mut failed = None;
                if let Some(t) = self.tab_mut(tab)
                    && let TabKind::Data(d) = &mut t.kind
                {
                    d.structure = match result {
                        Ok(v) => Load::Ready(v),
                        Err(e) => Load::Failed(e),
                    };
                    return;
                }
                if let Some(t) = self.tab_mut(tab)
                    && let TabKind::Structure(s) = &mut t.kind
                {
                    t.unseen = !active;
                    s.loaded = Some(now);
                    s.structure = match result {
                        Ok(v) => {
                            s.ddl = text_editor::Content::with_text(&v.ddl);
                            Load::Ready(v)
                        }
                        Err(e) => {
                            failed = Some(e.clone());
                            Load::Failed(e)
                        }
                    };
                }
                if let (Some(label), Some(e)) = (label, failed) {
                    self.toast(ToastKind::Error, format!("Loading {label} failed"), e);
                }
                self.animate(600);
            }
            Response::RowFetched(tab, result) => {
                let now = self.motion.now;
                if let Some(editor) = &mut self.row_editor
                    && editor.tab == tab
                {
                    editor.loaded(result, now);
                    self.animate(900);
                }
            }
            Response::EditDone {
                conn,
                tab,
                edit,
                result,
            } => {
                let label = self.edit_label(conn, &edit);
                self.edit_done(&label, tab, &edit, result.map_err(|e| e.to_string()));
            }
            Response::Exported {
                tab,
                sql,
                result,
                lost_session,
                in_transaction,
            } => {
                self.follow_transaction(tab, &sql, result.is_ok(), lost_session, in_transaction);
                let task = self.exported(tab, result);
                self.tasks.push(task);
            }
            Response::QueryDone {
                tab,
                sql,
                result,
                lost_session,
                in_transaction,
                session_database,
            } => {
                self.follow_transaction(tab, &sql, result.is_ok(), lost_session, in_transaction);
                let now = self.motion.now;
                let active = self.active_tab == Some(tab);
                let Some(label) = self.tab(tab).map(|t| self.tab_label(t)) else {
                    return;
                };
                let dialect = self
                    .tab(tab)
                    .map_or(Dialect::MySql, |t| self.dialect(t.conn));
                let server = self.tab(tab).map(|t| self.server(t.conn));
                let Some(t) = self.tab_mut(tab) else {
                    return;
                };
                t.unseen = !active;
                if let TabKind::Data(d) = &mut t.kind {
                    d.loads.shown = d.loads.asked.clone();
                    let limit = d.loads.shown.limit;
                    let server = server.filter(|_| result.is_ok());
                    d.query.ran = server.map(|s| Ran::of_table(s, &sql, limit));
                }
                let ran = t.kind.query_mut().and_then(|q| q.ran.as_mut());
                if let (Some(ran), Some(server)) = (ran, server) {
                    ran.confirm(server);
                }
                if let (TabKind::Sql(s), Some(now)) = (&mut t.kind, session_database) {
                    s.session_database = now;
                    self.load_names(tab);
                }
                let Some(t) = self.tab_mut(tab) else {
                    return;
                };
                if matches!(t.kind.query(), Some(q) if matches!(q.doing, Doing::More)) {
                    t.unseen = false;
                    self.more_rows(tab, result);
                    return;
                }
                // A data tab in view shows its new rows itself (e.g. after a
                // sort click), so a success toast would only be noise.
                let quiet = active && matches!(t.kind, TabKind::Data(_));
                let is_table = matches!(t.kind, TabKind::Data(_));
                let Some(query) = t.kind.query_mut() else {
                    return;
                };
                query.running = false;
                query.first = None;
                // The user may be looking at the first rows already: they stay
                // where they are, with the others below them.
                let doing = std::mem::take(&mut query.doing);
                let seen = matches!(doing, Doing::Rest) && result.is_ok();
                // The table was in view already: that is not worth an animation,
                // and the user goes on at the same columns. With the same rows
                // also at the same height.
                let reloaded = match doing {
                    Doing::Reload { same } if result.is_ok() => Some(same),
                    _ => None,
                };
                let selection = query.selection.filter(|_| seen);
                if let Some(same) = reloaded {
                    if !same {
                        query.scroll.y = 0.0;
                    }
                } else if !seen {
                    // The rows of a table just appear: opening one is no news.
                    let opened = matches!(doing, Doing::Load) && result.is_ok();
                    query.finished = (!opened).then_some(now);
                    query.scroll = GridScroll::default();
                }
                let elapsed = query.started.map(|s| s.elapsed()).unwrap_or_default();
                let ms = elapsed.as_millis();
                let (log_line, toast) = match result {
                    Ok(sets) => {
                        // Prefer showing the first set that has rows.
                        query.selected = sets
                            .iter()
                            .position(|s| s.has_rows())
                            .unwrap_or(sets.len().saturating_sub(1));
                        let rows: usize = sets.iter().map(|s| s.rows.len()).sum();
                        let affected: u64 = sets.iter().map(|s| s.affected_rows).sum();
                        let summary = if sets.iter().any(|s| s.has_rows()) {
                            let part = sets.iter().any(|s| s.truncated);
                            let first = if part { "first " } else { "" };
                            format!("{first}{} row(s)", thousands(rows as u64))
                        } else {
                            format!("{affected} row(s) affected")
                        };
                        let n = sets.len();
                        query.sort = None;
                        query.natural = None;
                        query.set_results(sets);
                        query.selection = selection;
                        query.error = None;
                        let line = if is_table {
                            // Nobody typed this query, so say what it was.
                            format!("[{label}] {sql} · {summary} in {ms} ms")
                        } else {
                            format!("[{label}] {n} statement(s) executed in {ms} ms")
                        };
                        (
                            line,
                            (
                                ToastKind::Success,
                                format!("Done: {label}"),
                                format!("{n} statement(s) · {summary} · {ms} ms"),
                            ),
                        )
                    }
                    Err(e) => {
                        let failure = Failure::new(dialect, sql, e.into());
                        let log_line = format!("[{label}] {}", failure.full_text());
                        let summary = failure.summary();
                        query.error = Some(failure);
                        query.set_results(Vec::new());
                        (
                            log_line,
                            (ToastKind::Error, format!("Failed: {label}"), summary),
                        )
                    }
                };
                match reloaded {
                    Some(true) => {}
                    Some(false) => self.tasks.push(scroll_grid_to_top(tab)),
                    None if seen => {}
                    None => self.tasks.push(reset_grid_scroll(tab)),
                }
                // A menu of a cell is about the row that was there.
                let of_cell =
                    |m: &OpenMenu| matches!(m.menu, Menu::Cell { tab: t, .. } if t == tab);
                if !seen && self.menu.as_ref().is_some_and(of_cell) {
                    self.menu = None;
                }
                self.log(log_line);
                if quiet && toast.0 == ToastKind::Success {
                    // The rows are the news, not the line about them.
                    self.log_at = None;
                } else {
                    self.toast(toast.0, toast.1, toast.2);
                }
                self.animate(1200);
                self.load_fks_for_tab(tab);
                self.load_again(tab);
            }
        }
    }
}
