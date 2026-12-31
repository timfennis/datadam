//! Keyboard: moving between panes, arrow keys in the navigator and the grid,
//! and the global shortcuts, also those on the side of the mouse.

use super::*;

/// Global keyboard shortcuts, for keys no focused widget used.
pub(super) fn shortcut(
    event: Event,
    status: event::Status,
    _window: window::Id,
) -> Option<Message> {
    let (key, modifiers) = match event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => (key, modifiers),
        Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            return Some(Message::ModifiersChanged(m));
        }
        Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            return Some(Message::MouseReleased);
        }
        Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Back)) => {
            return Some(Message::Navigate { forward: false });
        }
        Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Forward)) => {
            return Some(Message::Navigate { forward: true });
        }
        _ => return None,
    };
    let free = status == event::Status::Ignored;
    match key.as_ref() {
        keyboard::Key::Character("a") if modifiers.command() && free => {
            return Some(Message::SelectAll);
        }
        keyboard::Key::Character("c") if modifiers.command() && free => {
            return Some(Message::CopySelection);
        }
        keyboard::Key::Character("f") if modifiers.command() && free => {
            return Some(Message::FocusNavigatorFilter);
        }
        keyboard::Key::Character("c" | "x") if modifiers.command() && !free => {
            return Some(Message::CopiedInField);
        }
        _ => {}
    }
    match key {
        // With Alt it asks for suggestions in the SQL editor.
        keyboard::Key::Named(key::Named::Escape) if !modifiers.alt() => Some(Message::Escape),
        keyboard::Key::Named(
            named @ (key::Named::Tab
            | key::Named::ArrowUp
            | key::Named::ArrowDown
            | key::Named::ArrowLeft
            | key::Named::ArrowRight
            | key::Named::Enter),
        ) if free && !modifiers.command() && !modifiers.control() && !modifiers.alt() => {
            Some(Message::NavKey {
                key: named,
                shift: modifiers.shift(),
            })
        }
        keyboard::Key::Named(key::Named::Enter)
            if modifiers.command() && status == event::Status::Ignored =>
        {
            Some(Message::RunActive {
                script: modifiers.shift(),
            })
        }
        _ => None,
    }
}

impl App {
    pub(super) fn pane_clicked(&mut self, pane: ActivePane) -> Task<Message> {
        self.pane = pane;
        self.completion = None;
        Task::none()
    }

    pub(super) fn set_modifiers(&mut self, m: keyboard::Modifiers) -> Task<Message> {
        self.modifiers = m;
        Task::none()
    }

    /// A dialog or confirmation is open: shortcuts for the main window wait.
    pub fn modal_open(&self) -> bool {
        self.dialog.is_some()
            || self.row_editor.is_some()
            || self.export_dialog.is_some()
            || self.password_prompt.is_some()
            || self.confirm_run.is_some()
            || self.confirm_discard.is_some()
            || self.confirm_delete.is_some()
            || self.large_copy.is_some()
    }

    /// The panes Tab moves through, in order: the navigator, the SQL editor
    /// (SQL tab), the drawing (tab with related rows) and the result grid (when
    /// the active tab shows rows).
    pub fn pane_order(&self) -> Vec<ActivePane> {
        let mut order = vec![ActivePane::Navigator];
        let Some(tab) = self.active_tab.and_then(|id| self.tab(id)) else {
            return order;
        };
        if matches!(tab.kind, TabKind::Sql(_)) {
            order.push(ActivePane::Editor);
        }
        if matches!(tab.kind, TabKind::Relations(_)) {
            order.push(ActivePane::Drawing);
        }
        if tab
            .kind
            .query()
            .and_then(QueryState::selected_result)
            .is_some_and(|rs| rs.has_rows() && !rs.rows.is_empty())
        {
            order.push(ActivePane::Grid);
        }
        order
    }

    /// Where the keyboard works: the navigator when the pane last chosen is
    /// not there (anymore) in the active tab. The grid takes over from a
    /// drawing: that was opened from one, and "Open table" leads to one.
    pub fn active_pane(&self) -> ActivePane {
        let order = self.pane_order();
        if order.contains(&self.pane) {
            self.pane
        } else if self.pane == ActivePane::Drawing && order.contains(&ActivePane::Grid) {
            ActivePane::Grid
        } else {
            ActivePane::Navigator
        }
    }

    /// Tab / Shift+Tab: the next or previous pane. Takes the text focus away
    /// from any field, and gives it to the editor when that is the new pane.
    pub(super) fn move_pane(&mut self, back: bool) -> Task<Message> {
        let order = self.pane_order();
        let at = order
            .iter()
            .position(|p| *p == self.active_pane())
            .unwrap_or(0);
        let next = if back {
            (at + order.len() - 1) % order.len()
        } else {
            (at + 1) % order.len()
        };
        self.pane = order[next];
        self.completion = None;
        let unfocus = iced::advanced::widget::operate(
            iced::advanced::widget::operation::focusable::unfocus(),
        );
        match (self.pane, self.active_tab) {
            (ActivePane::Editor, Some(tab)) => {
                unfocus.chain(operation::focus(ui::tabs::editor_id(tab)))
            }
            _ => unfocus,
        }
    }

    /// Tab / Shift+Tab in a data tab: through its fields, and from the last one
    /// to the rows or from the first one to the navigator.
    pub(super) fn tab_in_data(
        &mut self,
        tab: TabId,
        field: Option<usize>,
        back: bool,
    ) -> Task<Message> {
        self.completion = None;
        let Some(field) = field else {
            return self.move_pane(back);
        };
        let next = if back {
            field.checked_sub(1)
        } else {
            Some(field + 1)
        };
        let fields = ui::tabs::data_fields(tab);
        if let Some(id) = next.and_then(|i| fields.into_iter().nth(i)) {
            return operation::focus(id);
        }
        self.pane = if back {
            ActivePane::Navigator
        } else {
            ActivePane::Grid
        };
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }

    pub(super) fn nav_key(&mut self, key: key::Named, shift: bool) -> Task<Message> {
        match key {
            key::Named::Tab => match self.active_tab {
                // Only the widgets know whether a field has the focus.
                Some(tab) if self.data_tab(tab).is_some() => iced::advanced::widget::operate(
                    ui::focus::which_focused(ui::tabs::data_fields(tab).into()),
                )
                .map(move |field| Message::TabInData {
                    tab,
                    field,
                    back: shift,
                }),
                _ => self.move_pane(shift),
            },
            _ if self.active_pane() == ActivePane::Grid => self.grid_key(key, shift),
            _ if self.active_pane() == ActivePane::Drawing => self.drawing_key(key),
            _ if self.active_pane() == ActivePane::Navigator => {
                iced::advanced::widget::operate(ui::focus::which_focused(vec![
                    ui::navigator::filter_id(),
                ]))
                .map(move |field| Message::NavigatorKey {
                    key,
                    in_filter: field.is_some(),
                })
            }
            _ => Task::none(),
        }
    }

    pub(super) fn on_navigator_key(&mut self, key: key::Named, in_filter: bool) -> Task<Message> {
        match key {
            _ if !in_filter => self.navigator_key(key),
            key::Named::ArrowDown => self.leave_filter_down(),
            _ => Task::none(),
        }
    }

    /// An arrow or Enter in the navigator.
    pub(super) fn navigator_key(&mut self, key: key::Named) -> Task<Message> {
        let nodes = self.navigator_nodes();
        if nodes.is_empty() {
            return Task::none();
        }
        let at = self
            .selected
            .as_ref()
            .and_then(|s| nodes.iter().position(|n| n == s));
        let Some(at) = at else {
            // Nothing (visible) selected: any key starts at the top.
            self.select(nodes[0].clone());
            self.reveal_selected();
            return Task::none();
        };
        let node = nodes[at].clone();
        let parent = parent_of(&node);
        let expandable = !matches!(node, Node::Table(..));
        let open = self.is_open(&node);
        match key {
            key::Named::ArrowUp => self.select(nodes[at.saturating_sub(1)].clone()),
            key::Named::ArrowDown => self.select(nodes[(at + 1).min(nodes.len() - 1)].clone()),
            key::Named::ArrowRight if expandable && !open => self.toggle(node),
            key::Named::ArrowRight => {
                // Into the first child, if it is shown.
                if let Some(next) = nodes.get(at + 1)
                    && parent_of(next).as_ref() == Some(&node)
                {
                    self.select(next.clone());
                }
            }
            key::Named::ArrowLeft if expandable && open => self.toggle(node),
            key::Named::ArrowLeft => {
                if let Some(p) = parent {
                    self.select(p);
                }
            }
            key::Named::Enter => match node {
                Node::Table(conn, database, table) => self.handle_action(Action::OpenData {
                    conn,
                    database,
                    table,
                }),
                other => self.toggle(other),
            },
            _ => {}
        }
        self.reveal_selected();
        Task::none()
    }

    /// An arrow in the grid: moves the selected cell (Shift: only the focus
    /// of the block) and scrolls it into view.
    pub(super) fn grid_key(&mut self, key: key::Named, shift: bool) -> Task<Message> {
        use crate::ui::results::{NUMBER_WIDTH, ROW_HEIGHT, column_widths};
        let Some(tab) = self.active_tab else {
            return Task::none();
        };
        let font = self.grid_font();
        let Some(q) = self.active_query_mut() else {
            return Task::none();
        };
        let Some(rs) = q.selected_result() else {
            return Task::none();
        };
        let (rows, cols) = (rs.rows.len(), rs.columns.len());
        if rows == 0 || cols == 0 {
            return Task::none();
        }
        let widths = column_widths(rs, font);
        let Some(sel) = q.selection else {
            if matches!(
                key,
                key::Named::ArrowUp
                    | key::Named::ArrowDown
                    | key::Named::ArrowLeft
                    | key::Named::ArrowRight
            ) {
                q.selection = Some(GridSelection {
                    anchor: (0, 0),
                    focus: (0, 0),
                    dragging: false,
                });
            }
            return Task::none();
        };
        let (row, col) = sel.focus;
        let focus = match key {
            key::Named::ArrowUp => (row.saturating_sub(1), col),
            key::Named::ArrowDown => ((row + 1).min(rows - 1), col),
            key::Named::ArrowLeft => (row, col.saturating_sub(1)),
            key::Named::ArrowRight => (row, (col + 1).min(cols - 1)),
            _ => return Task::none(),
        };
        q.selection = Some(GridSelection {
            anchor: if shift { sel.anchor } else { focus },
            focus,
            dragging: false,
        });

        // Scroll the focus cell into view (not before the grid was measured).
        let scroll = q.scroll;
        let mut y = scroll.y;
        if scroll.height > 0.0 {
            let top = focus.0 as f32 * ROW_HEIGHT;
            if top < y {
                y = top;
            } else if top + ROW_HEIGHT > y + scroll.height {
                y = top + ROW_HEIGHT - scroll.height;
            }
        }
        let mut x = scroll.x;
        if scroll.width > 0.0 {
            let left = NUMBER_WIDTH + widths[..focus.1].iter().sum::<f32>();
            let right = left + widths[focus.1];
            // The row numbers stay in view at the left edge.
            if left - NUMBER_WIDTH < x {
                x = left - NUMBER_WIDTH;
            } else if right > x + scroll.width {
                x = right - scroll.width;
            }
        }
        if (x, y) == (scroll.x, scroll.y) {
            return Task::none();
        }
        q.scroll.x = x;
        q.scroll.y = y;
        Task::batch([
            operation::scroll_to(
                grid_body_id(tab),
                AbsoluteOffset {
                    x: Some(x),
                    y: Some(y),
                },
            ),
            operation::scroll_to(
                grid_header_id(tab),
                AbsoluteOffset {
                    x: Some(x),
                    y: None,
                },
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::mouse::{self, Button};

    #[test]
    fn side_buttons_of_the_mouse_navigate() {
        let pressed = |button| {
            // Also over a widget that takes the press.
            shortcut(
                Event::Mouse(mouse::Event::ButtonPressed(button)),
                event::Status::Captured,
                window::Id::unique(),
            )
        };
        assert!(matches!(
            pressed(Button::Back),
            Some(Message::Navigate { forward: false })
        ));
        assert!(matches!(
            pressed(Button::Forward),
            Some(Message::Navigate { forward: true })
        ));
        assert!(pressed(Button::Middle).is_none());
    }

    #[test]
    fn shortcuts_with_a_letter_know_whether_a_field_used_it() {
        let press = |c: &str, status| {
            let key = keyboard::Key::Character(c.into());
            let event = keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::COMMAND,
                text: None,
                repeat: false,
            };
            shortcut(Event::Keyboard(event), status, window::Id::unique())
        };
        let (used, free) = (event::Status::Captured, event::Status::Ignored);
        for c in ["c", "x"] {
            assert!(matches!(press(c, used), Some(Message::CopiedInField)));
        }
        assert!(matches!(press("c", free), Some(Message::CopySelection)));
        assert!(matches!(
            press("f", free),
            Some(Message::FocusNavigatorFilter)
        ));
        assert!(press("f", used).is_none());
        assert!(press("x", free).is_none() && press("v", used).is_none());
    }
}
