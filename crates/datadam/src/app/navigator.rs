//! The navigator tree on the left.

use super::tree::place_at_top;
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

/// A row that stays where it is on the screen while lists around it change.
#[derive(Debug)]
pub(super) struct Hold {
    /// Another number for each, so the view knows a new one.
    id: u64,
    node: Node,
    /// From the top of the view to its own place, which can be above that.
    own: f32,
    /// To where it shows. Not the same when it stays at the top.
    at: f32,
    /// How far it was open.
    open: f32,
}

/// What happens to the list below a node.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Change {
    Folds,
    Arrives,
    /// By something short, at once.
    Replaced,
}

/// Where the view is while a row is held.
#[derive(Clone, Copy)]
pub struct Held {
    pub id: u64,
    pub top: f32,
    /// Nothing folds anymore, so this is the last time.
    pub last: bool,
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

    pub(super) fn navigator_scrolled(&mut self, view: NavView, by_user: bool) -> Task<Message> {
        self.nav_view = view;
        if by_user && let Some(hold) = self.nav_hold.take() {
            // From here on.
            self.hold_view(&hold.node, Change::Folds);
        }
        Task::none()
    }

    /// Has to come before the list of a node changes. What the user looks at stays
    /// where it is: the node, or the selected row when a list arrives above it, or
    /// else the first row in view.
    pub(super) fn hold_view(&mut self, node: &Node, change: Change) {
        if self.nav_view.size.height <= 0.0 {
            return;
        }
        let tree = self.tree(self.nav_width());
        let top = self.nav_top(&tree);
        let pinned = tree.pinned(top);
        let covered = pinned.iter().map(|(_, at)| at + ROW).fold(0.0, f32::max);
        let bottom = top + self.nav_view.size.height;
        let nodes = tree.rows.iter().filter_map(|row| Some((row.node()?, row)));
        let mut in_view = nodes
            .skip_while(|(_, row)| row.top + row.shown <= top + covered)
            .take_while(|(_, row)| row.top < bottom)
            .map(|(node, row)| (node, row, row.top - top));
        // The database before its connection.
        let mut stay = pinned.iter().rev().filter_map(|(row, at)| {
            let row = &tree.rows[*row];
            Some((row.node()?, row, *at))
        });
        let selected = in_view
            .clone()
            .find(|(n, ..)| Some(*n) == self.selected.as_ref());
        let changed = stay.clone().chain(in_view.clone()).find(|r| r.0 == node);
        let first = match change {
            Change::Arrives => selected.or(changed),
            Change::Folds | Change::Replaced => changed.or(selected),
        };
        let found = first.or_else(|| in_view.next()).or_else(|| stay.next());
        let hold = found.map(|(held, row, at)| {
            let (own, at) = match change {
                // Too little is left below it to be anywhere but at its own place.
                Change::Replaced if held == node => {
                    let own = at.max(place_at_top(row));
                    (own, own)
                }
                _ => (row.top - top, at),
            };
            Hold {
                id: self.nav_holds + 1,
                node: held.clone(),
                own,
                at,
                open: self.folded(held),
            }
        });
        self.nav_holds += 1;
        self.nav_hold = hold;
    }

    /// How far the view is scrolled in this tree.
    fn nav_top(&self, tree: &Tree) -> f32 {
        let top = self.nav_held(tree).map_or(self.nav_view.top, |h| h.top);
        ui::navigator::limit_top(top, tree.height, self.nav_view.size.height).round()
    }

    /// Where the view has to be for the row that is held.
    pub fn nav_held(&self, tree: &Tree) -> Option<Held> {
        let hold = self.nav_hold.as_ref()?;
        let row = tree.rows.iter().position(|r| r.node() == Some(&hold.node));
        let top = row.map_or(self.nav_view.top, |i| {
            let row = &tree.rows[i];
            // When its list closes, the rows below come up to it, and then the
            // view goes back with them. A row that was pushed out comes back.
            let at = if hold.open > 0.0 && !self.is_open(&hold.node) {
                let part = self.folded(&hold.node) / hold.open;
                ui::anim::lerp(hold.at.max(place_at_top(row)), hold.at, part)
            } else {
                hold.at
            };
            (row.top - hold.own).min(tree.list_end(i) - ROW - at)
        });
        Some(Held {
            id: hold.id,
            top,
            last: !self.is_folding(),
        })
    }

    pub(super) fn navigator_settled(&mut self, id: u64) -> Task<Message> {
        if self.nav_hold.as_ref().is_some_and(|h| h.id == id) && !self.is_folding() {
            self.nav_hold = None;
        }
        Task::none()
    }

    /// The view is where the selected row is, whatever changes.
    pub(super) fn navigator_revealed(&mut self) -> Task<Message> {
        self.nav_hold = None;
        Task::none()
    }

    /// Scrolls the navigator so all of the selected row is in view, when the
    /// lists that fold now are done.
    pub fn reveal_selected(&self) -> Task<Message> {
        let tree = self.tree_after_folds(f32::INFINITY);
        let selected = |r: &TreeRow| r.node().is_some() && r.node() == self.selected.as_ref();
        let Some(row) = tree.rows.iter().position(selected) else {
            return Task::none();
        };
        ui::navigator::reveal(Reveal {
            covered: place_at_top(&tree.rows[row]),
            tree,
            row,
        })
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
