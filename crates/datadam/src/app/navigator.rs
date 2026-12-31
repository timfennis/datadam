//! The navigator tree on the left.

use super::*;

/// The item one level up in the navigator tree.
pub(super) fn parent_of(node: &Node) -> Option<Node> {
    match node {
        Node::Conn(_) => None,
        Node::Db(c, _) => Some(Node::Conn(*c)),
        Node::Table(c, d, _) => Some(Node::Db(*c, d.clone())),
    }
}

impl App {
    pub(super) fn on_toggle(&mut self, node: Node) -> Task<Message> {
        self.toggle(node);
        Task::none()
    }

    pub(super) fn on_select(&mut self, node: Node) -> Task<Message> {
        self.select(node);
        Task::none()
    }

    pub(super) fn select(&mut self, node: Node) {
        if self.selected.as_ref() != Some(&node) {
            self.selected = Some(node);
            self.selected_at = Some(self.motion.now);
            self.animate(200);
        }
    }

    pub(super) fn toggle(&mut self, node: Node) {
        self.select(node.clone());
        let open = !self.is_open(&node);
        self.set_open(&node, open);
        if !open {
            return;
        }
        match node {
            Node::Conn(id) => {
                let state = self.conns.entry(id).or_default();
                match state.status {
                    // Expanding a connection connects it.
                    ConnStatus::Disconnected => self.start_connect(id),
                    ConnStatus::Connected(_) if matches!(state.databases, Load::Idle) => {
                        self.handle_action(Action::RefreshDatabases(id))
                    }
                    _ => {}
                }
            }
            Node::Db(id, db) => {
                let needs_load = self
                    .conns
                    .get(&id)
                    .and_then(|s| s.tables.get(&db))
                    .is_none_or(|l| matches!(l, Load::Idle));
                if needs_load {
                    self.handle_action(Action::LoadTables(id, db));
                }
            }
            Node::Table(..) => {}
        }
    }

    /// The server's row estimate of a table, if the navigator loaded it.
    pub fn table_estimate(&self, conn: ConnId, database: &str, table: &str) -> Option<u64> {
        match self.conns.get(&conn)?.tables.get(database)? {
            Load::Ready(tables) => tables.iter().find(|t| t.name == table)?.rows_estimate,
            _ => None,
        }
    }
}
