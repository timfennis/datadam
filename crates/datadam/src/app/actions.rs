//! Actions from menus and buttons.

use super::navigator::Change;
use super::*;

impl App {
    pub(super) fn on_action(&mut self, action: Action) -> Task<Message> {
        self.handle_action(action);
        Task::none()
    }

    pub(super) fn handle_action(&mut self, action: Action) {
        match action {
            Action::NewConnection(kind) => {
                self.open_dialog(ConnectionConfig::new(kind), true);
            }
            Action::EditConnection(id) => {
                if let Some(cfg) = self.config.get(id).cloned() {
                    self.open_dialog(cfg, false);
                }
            }
            Action::DeleteConnection(id) => {
                if !self.ask_before_discard(PendingDiscard::Delete(id)) {
                    self.delete_connection(id);
                }
            }
            Action::Connect(id) => {
                self.set_open(&Node::Conn(id), true);
                self.start_connect(id);
            }
            Action::Disconnect(id) => {
                if !self.ask_before_discard(PendingDiscard::Disconnect(id)) {
                    self.disconnect(id);
                }
            }
            Action::RefreshDatabases(id) => {
                self.hold_view(&Node::Conn(id), Change::Replaced);
                self.keep_open(&Node::Conn(id));
                let state = self.conns.entry(id).or_default();
                state.databases = Load::Loading;
                state.tables.clear();
                state.forget_keys();
                self.dispatch(id, Request::ListDatabases(id));
                // Grids on screen keep their links.
                let tabs: Vec<TabId> = self
                    .tabs
                    .iter()
                    .filter(|t| t.conn == id)
                    .map(|t| t.id)
                    .collect();
                for tab in tabs {
                    self.load_fks_for_tab(tab);
                }
                self.load_names_for_tabs(id);
            }
            Action::LoadTables(id, database) => {
                let node = Node::Db(id, database.clone());
                self.hold_view(&node, Change::Replaced);
                self.keep_open(&node);
                let state = self.conns.entry(id).or_default();
                state.tables.insert(database.clone(), Load::Loading);
                self.dispatch(id, Request::ListTables { conn: id, database });
            }
            Action::OpenSql {
                conn,
                database,
                sql,
            } => {
                let database =
                    database.or_else(|| self.config.get(conn).and_then(|c| c.default_schema()));
                let split = pane_grid::State::with_configuration(Configuration::Split {
                    axis: Axis::Horizontal,
                    ratio: 0.4,
                    a: Box::new(Configuration::Pane(SqlPane::Editor)),
                    b: Box::new(Configuration::Pane(SqlPane::Results)),
                });
                let editor = text_editor::Content::with_text(&sql);
                self.open_tab(
                    conn,
                    "SQL".into(),
                    TabKind::Sql(SqlTab {
                        history: edit_history::EditHistory::new(&editor),
                        editor,
                        database,
                        split,
                        query: QueryState::default(),
                        commit_mode: CommitMode::default(),
                        tx: Transaction::default(),
                        began: false,
                        ending: None,
                        session_database: SessionDatabase::default(),
                        tables_changed: false,
                    }),
                );
                // Make sure the connection (and so the database list) is there.
                self.start_connect(conn);
                self.load_names_for_tabs(conn);
            }
            Action::OpenData {
                conn,
                database,
                table,
            } => self.open_data(conn, database, table, None),
            Action::OpenStructure {
                conn,
                database,
                table,
            } => {
                let existing = self.tabs.iter().find(|t| {
                    t.conn == conn
                        && matches!(&t.kind, TabKind::Structure(s) if s.database == database && s.table == table)
                });
                if let Some(t) = existing {
                    self.show_tab(t.id);
                    return;
                }
                let id = self.open_tab(
                    conn,
                    format!("⚙ {database}.{table}"),
                    TabKind::Structure(StructureTab {
                        database: database.clone(),
                        table: table.clone(),
                        structure: Load::Loading,
                        props: Load::Loading,
                        count: CountState::Idle,
                        view: StructureView::Columns,
                        ddl: text_editor::Content::new(),
                        loaded: None,
                    }),
                );
                self.dispatch(
                    conn,
                    Request::LoadStructure {
                        conn,
                        tab: id,
                        database: database.clone(),
                        table: table.clone(),
                    },
                );
                self.dispatch(
                    conn,
                    Request::TableProps {
                        conn,
                        tab: id,
                        database,
                        table,
                    },
                );
            }
            Action::ReloadData(tab) => self.reload_data(tab),
            Action::ShowRelations(tab, row) => self.show_relations(tab, row),
            Action::EditRow(tab, row) | Action::DuplicateRow(tab, row) => {
                let duplicate = matches!(action, Action::DuplicateRow(..));
                let Some(key) = self.data_tab(tab).and_then(|d| d.row_key(row)) else {
                    return;
                };
                let mode = if duplicate {
                    Mode::Insert { from: Some(key) }
                } else {
                    Mode::Edit(key)
                };
                self.open_row_editor(tab, mode);
            }
            Action::AddRow(tab) => self.open_row_editor(tab, Mode::Insert { from: None }),
            Action::DeleteRow(tab, row) => {
                if !self.can_change_rows(tab) {
                    return;
                }
                if let Some(key) = self.data_tab(tab).and_then(|d| d.row_key(row)) {
                    self.confirm_delete = Some((tab, key, self.motion.now));
                    self.animate(300);
                }
            }
            Action::ActivateTab(id) => {
                self.fk_peek = None;
                self.show_tab(id);
                if let Some(t) = self.tab_mut(id) {
                    t.unseen = false;
                }
            }
            Action::CloseTab(id) => {
                if !self.ask_before_discard(PendingDiscard::CloseTab(id)) {
                    self.close_tab(id);
                }
            }
        }
    }

    /// Deletes a connection with its password, and closes its tabs (rolling
    /// back what is open).
    pub(super) fn delete_connection(&mut self, id: ConnId) {
        let name = self.conn_name(id);
        self.disconnect(id);
        self.change_password(id, None);
        self.config.remove(id);
        self.conns.remove(&id);
        self.lost_passwords.remove(&id);
        self.tabs.retain(|t| t.conn != id);
        if self.active_tab.is_some_and(|a| self.tab(a).is_none()) {
            self.active_tab = self.tabs.last().map(|t| t.id);
        }
        self.save_config();
        self.log(format!("Connection {name} deleted"));
        self.toast(ToastKind::Info, "Connection deleted", name);
    }

    /// Closes a tab, and its session (rolling back what is open).
    pub(super) fn close_tab(&mut self, id: TabId) {
        self.stop_exports(|tab, _| tab == id);
        // A data tab has a session while it exports.
        if self.tab(id).is_some_and(|t| t.kind.query().is_some()) {
            self.send(Request::CloseSession(id));
        }
        self.fk_peek = None;
        if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
            self.tabs.remove(pos);
            if self.active_tab == Some(id) {
                self.active_tab = self
                    .tabs
                    .get(pos.min(self.tabs.len().saturating_sub(1)))
                    .map(|t| t.id);
            }
        }
    }
}
