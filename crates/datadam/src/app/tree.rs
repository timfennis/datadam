//! The tree of the navigator as one flat list of rows, each with its place:
//! what is drawn, and what the arrow keys walk through.

use std::ops::Range;

use super::navigator::Change;
use super::*;
use crate::ui::anim;
use crate::ui::navigator::error_text;

#[cfg(test)]
mod tests;

/// The height of a row.
pub const ROW: f32 = 24.0;
/// That of the button below a connection that failed.
const RETRY: f32 = 28.0;
/// How long a list takes to fold open or closed.
pub const FOLD_MS: u64 = 140;

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    Node(Node),
    Busy(&'static str),
    Note(&'static str),
    Error {
        /// For the tooltip.
        all: String,
        /// As much as fits in the row.
        shown: String,
    },
    Retry(ConnId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub kind: RowKind,
    /// 0 for a connection.
    pub depth: usize,
    pub parent: Option<Node>,
    pub top: f32,
    pub height: f32,
    /// How much of the height is not cut off by a list that folds. The next
    /// row starts right below this.
    pub shown: f32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Tree {
    pub rows: Vec<TreeRow>,
    pub height: f32,
}

/// The line that shows which rows are below a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// The row of the node, in [`Tree::rows`].
    pub row: usize,
    pub top: f32,
    pub height: f32,
}

/// A node that opens or closes, from where it was at that moment.
#[derive(Clone, Copy, Debug)]
pub struct Fold {
    pub from: f32,
    /// The same for the arrow. It differs when a list arrives in an open node:
    /// that folds open from the height of "Loading…", but the arrow is there.
    pub arrow: f32,
    pub at: Instant,
}

/// Where in the view a row stays, below those of the levels above it.
pub(super) fn place_at_top(row: &TreeRow) -> f32 {
    row.depth as f32 * ROW
}

impl TreeRow {
    pub fn node(&self) -> Option<&Node> {
        match &self.kind {
            RowKind::Node(node) => Some(node),
            _ => None,
        }
    }
}

impl Tree {
    fn push(&mut self, kind: RowKind, depth: usize, parent: Option<Node>, height: f32) {
        self.rows.push(TreeRow {
            kind,
            depth,
            parent,
            top: self.height,
            height,
            shown: height,
        });
        self.height += height;
    }

    /// Leaves `part` of the height of the rows from `first` on, in whole pixels:
    /// iced scrolls by those, and the rows below would shake against it.
    fn cut(&mut self, first: usize, part: f32) {
        let Some(top) = self.rows.get(first).map(|r| r.top) else {
            return;
        };
        let end = top + ((self.height - top) * part).round();
        let kept = self.rows[first..].partition_point(|r| r.top < end);
        self.rows.truncate(first + kept);
        if let Some(last) = self.rows[first..].last_mut() {
            last.shown = last.shown.min(end - last.top);
        }
        self.height = end;
    }

    /// The rows with a part in a view from `top` on.
    pub fn in_view(&self, top: f32, height: f32) -> Range<usize> {
        let first = self.rows.partition_point(|r| r.top + r.shown <= top);
        let count = self.rows[first..].partition_point(|r| r.top < top + height);
        first..first + count
    }

    /// The rows that stay at the top of a view from `top` on, and where in it.
    /// The next row of the same or a higher level pushes them up. The first covers
    /// the second.
    pub fn pinned(&self, top: f32) -> Vec<(usize, f32)> {
        let mut pinned = Vec::new();
        for line in self.lines() {
            let row = &self.rows[line.row];
            let place = place_at_top(row);
            let end = line.top + line.height;
            if row.top < top + place && end > top + place {
                pinned.push((line.row, place.min(end - top - ROW)));
            }
        }
        pinned
    }

    /// Where the list below a row ends, or the row itself without one.
    pub fn list_end(&self, row: usize) -> f32 {
        let own = &self.rows[row];
        let line = self.lines().into_iter().find(|l| l.row == row);
        line.map_or(own.top + own.shown, |l| l.top + l.height)
    }

    /// The lines of the nodes with rows below them.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        // The nodes of which the last row did not come yet.
        let mut open: Vec<usize> = Vec::new();
        let mut end = |row: usize, at: f32| {
            let top = self.rows[row].top + self.rows[row].shown;
            if at > top {
                let height = at - top;
                lines.push(Line { row, top, height });
            }
        };
        for (i, row) in self.rows.iter().enumerate() {
            while let Some(last) = open.pop_if(|o| self.rows[*o].depth >= row.depth) {
                end(last, row.top);
            }
            if matches!(row.kind, RowKind::Node(_)) {
                open.push(i);
            }
        }
        for last in open {
            end(last, self.height);
        }
        lines.sort_by_key(|l| l.row);
        lines
    }
}

/// How a tree is built.
#[derive(Clone, Copy)]
struct Look {
    /// Only the height of an error depends on it.
    width: f32,
    /// In the middle of folding, or as it will be after that.
    folding: bool,
}

impl App {
    /// The rows as they are now, in the middle of folding too. With an infinite
    /// `width` an error is one line high; the rows are the same.
    pub fn tree(&self, width: f32) -> Tree {
        self.build(Look {
            width,
            folding: true,
        })
    }

    /// The rows as they will be when nothing folds anymore.
    pub(super) fn tree_after_folds(&self, width: f32) -> Tree {
        self.build(Look {
            width,
            folding: false,
        })
    }

    /// The navigator's items in the order it shows them: connections, the
    /// databases of an open connection, the tables of an open database. Lines
    /// that only say something (loading, errors) are not items. A list that
    /// folds counts as done, so the keys act on where the tree is going.
    pub fn navigator_nodes(&self) -> Vec<Node> {
        let nodes = self
            .tree_after_folds(f32::INFINITY)
            .rows
            .into_iter()
            .map(|r| r.kind);
        nodes
            .filter_map(|kind| match kind {
                RowKind::Node(node) => Some(node),
                _ => None,
            })
            .collect()
    }

    fn build(&self, look: Look) -> Tree {
        let mut tree = Tree::default();
        for connection in &self.config.connections {
            self.add(&mut tree, Node::Conn(connection.id), None, look);
        }
        tree
    }

    /// Adds a connection or a database, with what is below it.
    fn add(&self, tree: &mut Tree, node: Node, parent: Option<Node>, look: Look) {
        let depth = usize::from(parent.is_some());
        tree.push(RowKind::Node(node.clone()), depth, parent, ROW);
        let part = match look.folding {
            true => self.folded(&node),
            false => f32::from(self.is_open(&node)),
        };
        if part > 0.0 {
            let first = tree.rows.len();
            self.add_list(tree, &node, look);
            if part < 1.0 {
                tree.cut(first, part);
            }
        }
    }

    /// Adds all that is below a node.
    fn add_list(&self, tree: &mut Tree, node: &Node, look: Look) {
        let (Node::Conn(id) | Node::Db(id, _) | Node::Table(id, ..)) = node;
        let Some(state) = self.conns.get(id) else {
            return;
        };
        let depth = match node {
            Node::Conn(_) => 1,
            _ => 2,
        };
        let parent = || Some(node.clone());
        let busy = |tree: &mut Tree, what| tree.push(RowKind::Busy(what), depth, parent(), ROW);
        let error = |tree: &mut Tree, e: &str| {
            // No need to measure it for the rows alone.
            let (shown, height) = match look.width.is_finite() {
                true => error_text(e, depth, look.width),
                false => (e.into(), ROW),
            };
            let all = e.into();
            tree.push(RowKind::Error { all, shown }, depth, parent(), height);
        };
        match (node, &state.status) {
            (Node::Table(..), _) | (_, ConnStatus::Disconnected) => {}
            (_, ConnStatus::Connecting) => busy(tree, "Connecting…"),
            (_, ConnStatus::Failed(e)) => {
                error(tree, e);
                tree.push(RowKind::Retry(*id), depth, parent(), RETRY);
            }
            (Node::Conn(_), ConnStatus::Connected(_)) => match &state.databases {
                Load::Idle | Load::Loading => busy(tree, "Loading databases…"),
                Load::Failed(e) => error(tree, e),
                Load::Ready(databases) => {
                    let shown = databases.iter().filter(|d| !self.is_filtered_out(*id, d));
                    for database in shown {
                        self.add(tree, Node::Db(*id, database.clone()), parent(), look);
                    }
                }
            },
            (Node::Db(_, database), ConnStatus::Connected(_)) => match state.tables.get(database) {
                None | Some(Load::Idle | Load::Loading) => busy(tree, "Loading tables…"),
                Some(Load::Failed(e)) => error(tree, e),
                Some(Load::Ready(tables)) if tables.is_empty() => {
                    tree.push(RowKind::Note("(no tables)"), depth, parent(), ROW);
                }
                Some(Load::Ready(tables)) => {
                    let kept = self.kept_tables(*id, database);
                    let shown: Vec<&TableInfo> = match kept {
                        Some(kept) => kept.iter().filter_map(|i| tables.get(*i)).collect(),
                        None => tables.iter().collect(),
                    };
                    tree.rows.reserve(shown.len());
                    for table in shown {
                        let table = Node::Table(*id, database.clone(), table.name.clone());
                        tree.push(RowKind::Node(table), depth, parent(), ROW);
                    }
                }
            },
        }
    }

    /// How high the list below a node is when it is open.
    fn list_height(&self, node: &Node) -> f32 {
        let mut tree = Tree::default();
        let look = Look {
            width: f32::INFINITY,
            folding: true,
        };
        self.add_list(&mut tree, node, look);
        tree.height
    }

    /// Whether a node is open, or on its way there. A filter opens those with a
    /// match below them, until they are folded by hand.
    pub fn is_open(&self, node: &Node) -> bool {
        !self.filter_folded.contains(node)
            && (self.expanded.contains(node)
                || self.filter_opened.contains(node)
                || self.has_match_below(node))
    }

    /// How far a node is open now: 0 when it is closed, 1 when it is open.
    pub fn folded(&self, node: &Node) -> f32 {
        self.on_the_way(node, |fold| fold.from)
    }

    /// The same for its arrow, that does not go back when a list arrives.
    pub fn arrow_turned(&self, node: &Node) -> f32 {
        self.on_the_way(node, |fold| fold.arrow)
    }

    fn on_the_way(&self, node: &Node, from: impl Fn(&Fold) -> f32) -> f32 {
        let end = f32::from(self.is_open(node));
        self.folds.get(node).map_or(end, |fold| {
            let part = self.motion.progress(Some(fold.at), FOLD_MS);
            anim::lerp(from(fold), end, part)
        })
    }

    /// Opens or closes a node, from where it is now.
    pub(super) fn set_open(&mut self, node: &Node, open: bool) {
        if self.is_open(node) == open {
            return;
        }
        let (from, arrow) = (self.folded(node), self.arrow_turned(node));
        self.hold_view(node, Change::Folds);
        // With a filter it is only until the text changes.
        match (self.is_filtering(), open) {
            (true, true) => {
                self.filter_folded.remove(node);
                self.filter_opened.insert(node.clone());
            }
            (true, false) => {
                self.filter_folded.insert(node.clone());
            }
            (false, true) => {
                self.expanded.insert(node.clone());
            }
            (false, false) => {
                self.expanded.remove(node);
            }
        }
        self.fold(node.clone(), from, arrow);
    }

    /// Puts a loaded list below a node with `put`. When the node is open, the
    /// list folds open from the height of what was there.
    pub(super) fn list_arrives(&mut self, node: Node, put: impl FnOnce(&mut Self)) {
        self.hold_view(&node, Change::Arrives);
        let (part, arrow) = (self.folded(&node), self.arrow_turned(&node));
        let before = match part > 0.0 {
            true => self.list_height(&node) * part,
            false => 0.0,
        };
        put(self);
        if before > 0.0 {
            let after = self.list_height(&node);
            let from = if after > before { before / after } else { 1.0 };
            self.fold(node, from, arrow);
        }
    }

    pub(super) fn is_folding(&self) -> bool {
        let running = |fold: &Fold| self.motion.running(Some(fold.at), FOLD_MS);
        self.folds.values().any(running)
    }

    fn fold(&mut self, node: Node, from: f32, arrow: f32) {
        // Those that are done do nothing anymore.
        let motion = self.motion;
        self.folds
            .retain(|_, fold| motion.running(Some(fold.at), FOLD_MS));
        if motion.enabled {
            let at = motion.now;
            self.folds.insert(node, Fold { from, arrow, at });
            self.animate(FOLD_MS + 50);
        }
    }

    /// The node of which the line is brighter: the one that the selected row is
    /// below, or the selected node itself when it is open.
    pub fn lit_level(&self) -> Option<Node> {
        let selected = self.selected.as_ref()?;
        if self.is_open(selected) {
            Some(selected.clone())
        } else {
            parent_of(selected)
        }
    }
}
