//! Messages: everything the UI and the worker tell the app.

use super::*;

/// Things the UI can ask for that change connections or tabs.
#[derive(Debug, Clone)]
pub enum Action {
    NewConnection(DriverKind),
    EditConnection(ConnId),
    DeleteConnection(ConnId),
    Connect(ConnId),
    Disconnect(ConnId),
    RefreshDatabases(ConnId),
    LoadTables(ConnId, String),
    OpenSql {
        conn: ConnId,
        database: Option<String>,
        sql: String,
    },
    OpenData {
        conn: ConnId,
        database: String,
        table: String,
    },
    OpenStructure {
        conn: ConnId,
        database: String,
        table: String,
    },
    ReloadData(TabId),
    /// Draws a row of a data tab with the rows related to it.
    ShowRelations(TabId, usize),
    EditRow(TabId, usize),
    DuplicateRow(TabId, usize),
    AddRow(TabId),
    DeleteRow(TabId, usize),
    ActivateTab(TabId),
    CloseTab(TabId),
}

#[derive(Debug, Clone)]
pub enum Message {
    Worker(Response),
    /// The answer to a connect, with the settings that were sent with it.
    ConnectAnswered {
        sent: Box<ConnectionConfig>,
        /// Whether to remember that the account has no password, when the server
        /// accepts this connect.
        no_password: bool,
        response: Response,
    },
    /// The answer to what a tab asked for.
    Answered {
        sent: Box<Sent>,
        response: Response,
    },
    /// The answer to saving or removing a password.
    PasswordAnswered {
        /// Which request this was for the connection.
        number: u64,
        /// The connection's name when it was asked: it can be deleted by now.
        name: String,
        response: Response,
    },
    /// Tab, an arrow key or Enter that no widget used.
    NavKey {
        key: key::Named,
        shift: bool,
    },
    /// The same in the navigator, once it is known whether the filter has the focus.
    NavigatorKey {
        key: key::Named,
        in_filter: bool,
    },
    /// The text in the filter of the navigator.
    NavigatorFilter(String),
    /// Ctrl+F: to the filter, when the navigator has the keyboard.
    FocusNavigatorFilter,
    /// A click somewhere in a pane.
    PaneClicked(ActivePane),
    /// Redraws while something moves; carries the frame time.
    Frame(Instant),
    DismissToast(u64),
    ToggleAnimations,
    ToggleMonoGrid,
    /// The close button, or Quit in the File menu.
    CloseRequested,
    /// The system wants Datadam to quit; with a [`Logout`] it waits for that.
    QuitRequested(Option<Logout>),
    /// Everything that had to happen before quitting is done.
    Exit,
    Escape,
    Do(Action),
    /// Opens a context menu at the mouse cursor.
    ShowMenu(Menu),
    /// Opens a menu at a fixed position (menu bar), or closes it when it is
    /// open there.
    ShowMenuAt(Menu, Point),
    /// Goes from the open menu of the menu bar to this one; `focus` when a key
    /// did it.
    MoveToMenu {
        menu: Menu,
        at: Point,
        focus: bool,
    },
    CloseMenu,
    /// Opens this submenu of the open menu; `focus` when a key did it.
    OpenSubmenu {
        menu: Menu,
        focus: bool,
    },
    /// The mouse is on the entry that leads to this submenu.
    HoverSubmenu(Menu),
    CloseSubmenu,
    /// The mouse came on (or left) this entry of a menu that leads to a submenu.
    OverMenuEntry {
        index: usize,
        on: bool,
    },
    SetTheme(ThemeChoice),
    /// Copies text; the second field says what, for the notification.
    Copy(String, String),
    CopyDdl(TabId),
    /// Count the rows of a Structure tab's table exactly.
    CountRows(TabId),
    CopyResult(TabId),
    /// A text field or the editor put something on the clipboard itself.
    CopiedInField,
    /// The text of [`App::copy_export`] number `number` is there.
    CopyReady {
        number: u64,
        /// What it is, for the notification.
        what: String,
        /// The button that was used.
        target: Option<CopyTarget>,
        /// With its number of characters.
        text: Result<(String, usize), String>,
    },
    PaneResized(pane_grid::ResizeEvent),
    Toggle(Node),
    Select(Node),
    /// The view of the navigator is at another place or has another size.
    NavigatorView(NavView),
    /// The user scrolled the navigator to here.
    NavigatorScrolled(f32),
    /// The view of the navigator is where it stays after a key or after a list
    /// changed. The number is that of [`App::nav_settled`].
    NavigatorSettled(u64),
    Editor(TabId, text_editor::Action),
    /// Undo (or redo) the last edit in a tab's SQL editor.
    UndoEdit {
        tab: TabId,
        redo: bool,
    },
    /// The list with suggestions in a tab's SQL editor.
    Completion(TypedIn, CompletionMessage),
    Ddl(TabId, text_editor::Action),
    Run {
        tab: TabId,
        script: bool,
    },
    /// Ctrl+Enter / Ctrl+Shift+Enter outside the editor: runs in the active tab.
    RunActive {
        script: bool,
    },
    SetDatabase(TabId, DbChoice),
    /// Tab or Shift+Tab in a data tab, while this one of its
    /// [`crate::ui::tabs::data_fields`] had the focus.
    TabInData {
        tab: TabId,
        field: Option<usize>,
        back: bool,
    },
    /// Typing, moving the caret or undoing in a field of the data viewer.
    Clause {
        tab: TabId,
        clause: Clause,
        edit: ClauseEdit,
    },
    Limit(TabId, String),
    SelectResult(TabId, usize),
    /// Click on a result column header: sort ascending, descending, then off.
    SortColumn(TabId, usize),
    StructureView(TabId, StructureView),
    SplitResized(TabId, pane_grid::ResizeEvent),
    GridScrolled(TabId, scrollable::Viewport),
    /// The header row of a grid was scrolled (horizontal offset).
    GridHeaderScrolled(TabId, f32),
    Dialog(DialogMessage),
    RowEditor(RowEditorMessage),
    PromptInput(String),
    PromptSubmit,
    PromptCancel,
    /// The user confirmed deleting the row in `App::confirm_delete`.
    ConfirmDelete,
    CancelDelete,
    /// Mouse down on a result cell: starts (or with Shift extends) a selection.
    CellPress {
        tab: TabId,
        row: usize,
        col: usize,
    },
    /// The mouse entered a result cell (extends a selection while dragging).
    CellEnter {
        tab: TabId,
        row: usize,
        col: usize,
    },
    /// The left mouse button went up anywhere.
    MouseReleased,
    /// Click on a row number: selects the whole row.
    RowPress {
        tab: TabId,
        row: usize,
    },
    ModifiersChanged(keyboard::Modifiers),
    /// Cmd/Ctrl+A outside text fields: select the whole result.
    SelectAll,
    /// Cmd/Ctrl+C outside text fields: copy the selection as TSV.
    CopySelection,
    /// Shows the row a foreign key cell refers to.
    PeekCell {
        tab: TabId,
        row: usize,
        col: usize,
    },
    /// Follows the foreign key in column `n` of the row shown in the peek.
    PeekFollow(usize),
    PeekBack,
    /// The back or forward button of the mouse.
    Navigate {
        forward: bool,
    },
    PeekClose,
    /// Opens the peeked row's table, filtered on that row.
    PeekOpenTable,
    /// Opens the export dialog for a tab's shown result.
    OpenExport(TabId),
    /// Where to save all rows of a query was chosen; `None` is cancelled.
    ExportTo {
        tab: TabId,
        job: Option<Box<ExportJob>>,
    },
    Export(ExportMessage),
    /// The export file was written (`None`: the save dialog was cancelled).
    ExportSaved(Result<Option<std::path::PathBuf>, String>),
    /// Run the SQL in `App::confirm_run` (after the user confirmed).
    ConfirmRun,
    CancelRun,
    /// Switch a SQL tab between auto-commit and manual commit.
    ToggleCommitMode(TabId),
    /// Commit (`commit`) or roll back a SQL tab's transaction.
    EndTransaction {
        tab: TabId,
        commit: bool,
    },
    /// Go ahead with `App::confirm_discard`, rolling back open transactions.
    ConfirmDiscard,
    CancelDiscard,
    /// Go ahead with `App::large_copy`.
    ConfirmLargeCopy,
    CancelLargeCopy,
    /// Something in the drawing of a row and the rows related to it.
    Relations(TabId, RelationsMessage),
    /// Updating Datadam itself.
    Update(updates::UpdateMessage),
}
