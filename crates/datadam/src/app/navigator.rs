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

/// How much of the top of the view is covered when this row is there.
fn covered_above(_row: &TreeRow) -> f32 {
    0.0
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

    pub(super) fn navigator_scrolled(&mut self, viewport: scrollable::Viewport) -> Task<Message> {
        self.nav_view = NavView {
            top: viewport.absolute_offset().y,
            size: viewport.bounds().size(),
        };
        Task::none()
    }

    /// Scrolls the navigator so all of the selected row is in view, when the
    /// lists that fold now are done.
    pub fn reveal_selected(&self) -> Task<Message> {
        let width = self.nav_view.size.width;
        let tree = self.tree_after_folds(if width > 0.0 { width } else { f32::INFINITY });
        let selected = self.selected.clone().map(RowKind::Node);
        let row = tree
            .rows
            .iter()
            .find(|r| Some(&r.kind) == selected.as_ref());
        let Some(row) = row else {
            return Task::none();
        };
        let top = row.top - covered_above(row);
        ui::navigator::reveal(top, row.top + row.height, tree.height).map(move |view| {
            let again = view.size.width != width;
            Message::NavigatorRevealed { view, again }
        })
    }

    pub(super) fn navigator_revealed(&mut self, view: NavView, again: bool) -> Task<Message> {
        self.nav_view = view;
        if again {
            self.reveal_selected()
        } else {
            Task::none()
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
