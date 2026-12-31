//! The navigator tree on the left.

use super::*;
use crate::ui::navigator::Reveal;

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
        self.reveal_if_seen_at(None)
    }

    /// Does `change`, which can put rows above the selected one. When that was in
    /// view, it stays there.
    pub(super) fn keep_in_view(&mut self, change: impl FnOnce(&mut Self)) {
        let place = |app: &Self, tree: Tree| {
            let row = &tree.rows[app.selected_row(&tree)?];
            Some((row.top, row.top + row.height))
        };
        let width = self.nav_width();
        let now = place(self, self.tree(width));
        let done = place(self, self.tree_after_folds(width));
        change(self);
        // Without a width the height of an error is not known.
        if width.is_infinite() || place(self, self.tree_after_folds(width)) != done {
            let seen_at = now.into_iter().chain(done).collect();
            let task = self.reveal_if_seen_at(Some(seen_at));
            self.tasks.push(task);
        }
    }

    fn reveal_if_seen_at(&self, seen_at: Option<Vec<(f32, f32)>>) -> Task<Message> {
        let tree = self.tree_after_folds(f32::INFINITY);
        let Some(row) = self.selected_row(&tree) else {
            return Task::none();
        };
        ui::navigator::reveal(Reveal {
            covered: covered_above(&tree.rows[row]),
            tree,
            row,
            seen_at,
            asked: self.nav_asked.clone(),
        })
    }

    fn selected_row(&self, tree: &Tree) -> Option<usize> {
        let selected = RowKind::Node(self.selected.clone()?);
        tree.rows.iter().position(|r| r.kind == selected)
    }

    /// The width of the tree, or an infinite one as long as it is not known.
    fn nav_width(&self) -> f32 {
        let width = self.nav_view.size.width;
        if width > 0.0 { width } else { f32::INFINITY }
    }

    /// The server's row estimate of a table, if the navigator loaded it.
    pub fn table_estimate(&self, conn: ConnId, database: &str, table: &str) -> Option<u64> {
        match self.conns.get(&conn)?.tables.get(database)? {
            Load::Ready(tables) => tables.iter().find(|t| t.name == table)?.rows_estimate,
            _ => None,
        }
    }
}
