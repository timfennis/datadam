//! The navigator tree on the left.

use iced::Size;

use super::tree::place_at_top;
use super::*;
use crate::ui::focus::scroll_to_show;
use crate::ui::navigator::limit_top;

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

/// What decides where the view of the navigator is, until it is there and nothing
/// folds anymore, or until the user scrolls.
#[derive(Debug)]
pub(super) enum Place {
    /// After a key: the selected row is in view, whatever changes.
    Selected,
    /// After another change of a list.
    Hold(Hold),
    /// Where the user scrolled to. When a tooltip comes or goes, iced lays out
    /// again before the app hears of the scroll, and takes it back.
    At(f32),
}

impl Hold {
    /// A row this far below the top of the view.
    pub(super) fn at(node: Node, at: f32) -> Self {
        Self {
            node,
            own: at,
            at,
            open: 0.0,
        }
    }

    pub(super) fn node(&self) -> &Node {
        &self.node
    }
}

impl App {
    pub(super) fn on_toggle(&mut self, node: Node) -> Task<Message> {
        self.forget_key();
        self.toggle(node);
        Task::none()
    }

    pub(super) fn on_select(&mut self, node: Node) -> Task<Message> {
        self.forget_key();
        self.select(node);
        Task::none()
    }

    /// A click is on what is in view: nothing has to scroll for it.
    fn forget_key(&mut self) {
        if matches!(self.nav_place, Some(Place::Selected)) {
            self.nav_place = None;
        }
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

    pub(super) fn navigator_view(&mut self, view: NavView) -> Task<Message> {
        // By a lower window, or by the line that no table matches.
        let lower = view.size.height < self.nav_view.size.height;
        let keep = lower && self.shows_selected();
        self.nav_view = view;
        if keep {
            self.reveal_selected();
        }
        Task::none()
    }

    /// Whether all of the selected row is in view, where it is by itself: one that
    /// only stays at the top does not count.
    fn shows_selected(&self) -> bool {
        let tree = self.tree(self.nav_width());
        let selected = |r: &&TreeRow| r.node().is_some() && r.node() == self.selected.as_ref();
        let Some(row) = tree.rows.iter().find(selected) else {
            return false;
        };
        // Less than a pixel can be missing, as iced scrolls by whole ones.
        let top = self.nav_top(&tree);
        let bottom = top + self.nav_view.size.height;
        row.top - place_at_top(row) > top - 1.0 && row.top + row.height < bottom + 1.0
    }

    pub(super) fn navigator_scrolled(&mut self, top: f32) -> Task<Message> {
        self.nav_view.top = top;
        match self.nav_place.take() {
            // From here on.
            Some(Place::Hold(hold)) => self.hold_view(&hold.node, Change::Folds),
            _ => self.set_nav_place(Some(Place::At(top))),
        }
        Task::none()
    }

    /// Has to come before the list of a node changes. What the user looks at stays
    /// where it is: the node, or the selected row when a list arrives above it, or
    /// else the first row in view. After a key, that goes on to decide.
    pub(super) fn hold_view(&mut self, node: &Node, change: Change) {
        // A frame before the change can still say that the view is where it stays.
        self.nav_places += 1;
        if self.nav_view.size.height <= 0.0 || matches!(self.nav_place, Some(Place::Selected)) {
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
                node: held.clone(),
                own,
                at,
                open: self.folded(held),
            }
        });
        self.set_nav_place(hold.map(Place::Hold));
    }

    pub(super) fn set_nav_place(&mut self, place: Option<Place>) {
        self.nav_places += 1;
        self.nav_place = place;
    }

    /// How far the view is scrolled in this tree.
    fn nav_top(&self, tree: &Tree) -> f32 {
        let size = Size::new(self.nav_width(), self.nav_view.size.height);
        let top = self.nav_wanted(tree, size).unwrap_or(self.nav_view.top);
        limit_top(top, tree.height, size.height).round()
    }

    /// Where a view of this size has to be, if the app decides that. It can be
    /// below the end of the tree.
    pub fn nav_wanted(&self, tree: &Tree, view: Size) -> Option<f32> {
        let top = match self.nav_place.as_ref()? {
            Place::Selected => self.top_for_selected(view),
            Place::Hold(hold) => self.top_for_held(tree, hold),
            Place::At(top) => Some(*top),
        };
        // Also when it can stay there: iced can have an offset beyond the end, and
        // would go there when a list opens.
        Some(top.unwrap_or(self.nav_view.top))
    }

    fn top_for_held(&self, tree: &Tree, hold: &Hold) -> Option<f32> {
        let mut rows = tree.rows.iter();
        let i = rows.position(|r| r.node() == Some(&hold.node))?;
        let row = &tree.rows[i];
        // When its list closes, the rows below come up to it, and then the
        // view goes back with them. A row that was pushed out comes back.
        let at = if hold.open > 0.0 && !self.is_open(&hold.node) {
            let part = self.folded(&hold.node) / hold.open;
            ui::anim::lerp(hold.at.max(place_at_top(row)), hold.at, part)
        } else {
            hold.at
        };
        Some((row.top - hold.own).min(tree.list_end(i) - ROW - at))
    }

    /// Where all of the selected row is in view when nothing folds anymore, as
    /// close as possible to where the view is. `None` when it is so already.
    fn top_for_selected(&self, view: Size) -> Option<f32> {
        let tree = self.tree_after_folds(view.width);
        let selected = |r: &&TreeRow| r.node().is_some() && r.node() == self.selected.as_ref();
        let row = tree.rows.iter().find(selected)?;
        let (top, bottom) = (row.top - place_at_top(row), row.top + row.height);
        let from = limit_top(self.nav_view.top, tree.height, view.height);
        scroll_to_show(top, bottom, from, view.height)
    }

    /// Whether the view is where it stays, with the number of what decided that.
    pub fn nav_settled(&self) -> Option<u64> {
        (self.nav_place.is_some() && !self.is_folding()).then_some(self.nav_places)
    }

    pub(super) fn navigator_settled(&mut self, number: u64) -> Task<Message> {
        if self.nav_settled() == Some(number) {
            self.nav_place = None;
        }
        Task::none()
    }

    /// Brings all of the selected row in view.
    pub(super) fn reveal_selected(&mut self) {
        self.set_nav_place(Some(Place::Selected));
    }

    /// The width of the tree, or an infinite one as long as it is not known.
    pub(super) fn nav_width(&self) -> f32 {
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
