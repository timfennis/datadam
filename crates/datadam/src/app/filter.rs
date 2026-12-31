//! The filter above the navigator. It looks in the lists that are loaded, and
//! never loads one.

use super::navigator::{Change, Hold, Place};
use super::tree::place_at_top;
use super::*;

/// The same for a capital and a small letter, wherever it is in a word.
fn folded_case(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// The places of the tables with this text, from [`App::wanted`], in their name.
fn keep(tables: &[TableInfo], wanted: &str) -> Vec<usize> {
    let found = |t: &TableInfo| folded_case(&t.name).contains(wanted);
    let tables = tables.iter().enumerate();
    tables.filter(|(_, t)| found(t)).map(|(i, _)| i).collect()
}

impl App {
    /// Whether there is something to filter by: spaces do not count.
    pub(super) fn is_filtering(&self) -> bool {
        !self.nav_filter.trim().is_empty()
    }

    fn wanted(&self) -> String {
        folded_case(self.nav_filter.trim())
    }

    /// Finds the matches in a list that arrives. Those in other lists stay.
    pub(super) fn filter_list(&mut self, id: ConnId, database: &str, tables: &[TableInfo]) {
        if self.is_filtering() {
            let kept = keep(tables, &self.wanted());
            let state = self.conns.entry(id).or_default();
            state.kept.insert(database.into(), kept);
        }
    }

    fn filter_all(&mut self) {
        let (filtering, wanted) = (self.is_filtering(), self.wanted());
        for state in self.conns.values_mut() {
            state.kept.clear();
            if !filtering {
                continue;
            }
            for (database, tables) in &state.tables {
                if let Load::Ready(tables) = tables {
                    state.kept.insert(database.clone(), keep(tables, &wanted));
                }
            }
        }
    }

    /// The places of the tables that the filter keeps in the list of a loaded
    /// database. `None` without a filter, or when it is not loaded.
    pub fn kept_tables(&self, id: ConnId, database: &str) -> Option<&[usize]> {
        if !self.is_filtering() {
            return None;
        }
        let state = self.conns.get(&id).filter(|s| s.is_connected())?;
        match state.tables.get(database)? {
            Load::Ready(_) => Some(state.kept.get(database).map_or(&[], Vec::as_slice)),
            _ => None,
        }
    }

    /// Whether a database is loaded and has no match, and was not opened by hand.
    pub(super) fn is_filtered_out(&self, id: ConnId, database: &str) -> bool {
        self.kept_tables(id, database).is_some_and(<[_]>::is_empty)
            && !self.filter_opened.contains(&Node::Db(id, database.into()))
    }

    pub(super) fn has_match_below(&self, node: &Node) -> bool {
        let has = |id, db: &str| self.kept_tables(id, db).is_some_and(|k| !k.is_empty());
        match node {
            Node::Conn(id) if self.is_filtering() => {
                let databases = self.conns.get(id).map_or(&[][..], |s| s.database_names());
                databases.iter().any(|db| has(*id, db))
            }
            Node::Db(id, db) => has(*id, db),
            Node::Conn(_) | Node::Table(..) => false,
        }
    }

    /// Whether there is a filter that no loaded table matches.
    pub fn finds_nothing(&self) -> bool {
        let connections = &self.config.connections;
        let has = |c: &ConnectionConfig| self.has_match_below(&Node::Conn(c.id));
        self.is_filtering() && !connections.iter().any(has)
    }

    /// What connects or loads while there is a filter stays open after it, if it is
    /// open now: that can be only because of a match, or by hand.
    pub(super) fn keep_open(&mut self, node: &Node) {
        if self.is_filtering() {
            for node in [Some(node.clone()), parent_of(node)].into_iter().flatten() {
                if self.is_open(&node) {
                    self.expanded.insert(node);
                }
            }
        }
    }

    pub(super) fn set_filter(&mut self, text: String) -> Task<Message> {
        if text.trim() == self.nav_filter.trim() {
            self.nav_filter = text;
            return Task::none();
        }
        if let Some(selected) = self.selected.clone() {
            self.hold_view(&selected, Change::Replaced);
        }
        self.nav_filter = text;
        self.filter_folded.clear();
        self.filter_opened.clear();
        // The tree is there at once.
        self.folds.clear();
        self.filter_all();
        if !self.is_filtering() {
            self.open_to_selected();
        }
        self.place_filtered();
        Task::none()
    }

    /// Opens what the selected row is below, if that row is still there.
    fn open_to_selected(&mut self) {
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let (Node::Conn(id) | Node::Db(id, _) | Node::Table(id, ..)) = &selected;
        let Some(state) = self.conns.get(id).filter(|s| s.is_connected()) else {
            return;
        };
        let has_database = |db: &String| state.database_names().contains(db);
        let there = match &selected {
            Node::Conn(_) => true,
            Node::Db(_, db) => has_database(db),
            Node::Table(_, db, table) => {
                let tables = state.tables.get(db);
                let has = |t: &Vec<TableInfo>| t.iter().any(|t| t.name == *table);
                has_database(db) && matches!(tables, Some(Load::Ready(t)) if has(t))
            }
        };
        if there {
            let above = std::iter::successors(parent_of(&selected), parent_of);
            self.expanded.extend(above);
        }
    }

    /// Keeps the selected row in view, where it was if it was in view. When the
    /// filter hides it, the first match is.
    fn place_filtered(&mut self) {
        let height = self.nav_view.size.height;
        if height <= 0.0 {
            return;
        }
        let tree = self.tree(self.nav_width());
        let selected = self.selected.as_ref();
        if tree
            .rows
            .iter()
            .any(|r| r.node().is_some() && r.node() == selected)
        {
            let held = match &self.nav_place {
                Some(Place::Hold(hold)) => Some(hold.node()) == selected,
                _ => false,
            };
            if !held {
                self.reveal_selected();
            }
            return;
        }
        let mut nodes = tree.rows.iter().filter_map(|r| Some((r.node()?, r)));
        if self.is_filtering()
            && let Some((node, row)) = nodes.find(|(n, _)| matches!(n, Node::Table(..)))
        {
            // Below the rows that stay, if it does not fit without scrolling.
            let at = match row.top + row.height <= height {
                true => row.top,
                false => place_at_top(row),
            };
            self.set_nav_place(Some(Place::Hold(Hold::at(node.clone(), at))));
        }
    }

    pub(super) fn focus_filter(&mut self) -> Task<Message> {
        if self.modal_open() || self.active_pane() != ActivePane::Navigator {
            return Task::none();
        }
        let focus = || {
            Task::done(Message::PaneClicked(ActivePane::Navigator))
                .chain(operation::focus(ui::navigator::filter_id()))
        };
        match self.active_tab {
            // Without rows the navigator counts as active, also when a field of the
            // tab has the keyboard. Only the widgets know that.
            Some(tab) if self.data_tab(tab).is_some() => iced::advanced::widget::operate(
                ui::focus::which_focused(ui::tabs::data_fields(tab).into()),
            )
            .then(move |field| match field {
                Some(_) => Task::none(),
                None => focus(),
            }),
            _ => focus(),
        }
    }

    /// Escape: iced already took the focus away from the field.
    pub(super) fn clear_filter(&mut self) -> Task<Message> {
        self.set_filter(String::new())
            .chain(operation::focus(ui::navigator::filter_id()))
    }

    /// Down in the field: to the first match, or to what it is folded away in.
    /// Without a filter to the selected row, or the first one.
    pub(super) fn leave_filter_down(&mut self) -> Task<Message> {
        let nodes = self.navigator_nodes();
        let to = if self.is_filtering() {
            let table = nodes.iter().find(|n| matches!(n, Node::Table(..)));
            table.or_else(|| {
                nodes
                    .iter()
                    .find(|n| self.has_match_below(n) && !self.is_open(n))
            })
        } else {
            let selected = nodes.iter().find(|n| Some(*n) == self.selected.as_ref());
            selected.or(nodes.first())
        };
        let Some(to) = to.cloned() else {
            return Task::none();
        };
        self.select(to);
        self.reveal_selected();
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }
}
