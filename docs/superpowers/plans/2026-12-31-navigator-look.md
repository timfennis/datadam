# Navigator Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A calmer navigator: new icons, less indentation, lists that fold smoothly, rows that stay in view, and a filter.

**Architecture:** `app/tree.rs` turns the state into one flat list of rows with known heights. The view, the
arrow keys, scrolling and the filter all use that list, and only the rows in view become widgets. The scroll
position lives in `App`, as it does for the result grid.

**Tech Stack:** Rust, iced 0.14 with the `svg` feature (new), `iced_test`.

**Spec:** `docs/superpowers/specs/2026-12-31-navigator-look-design.md` (approved)

## Global Constraints

- Rows are 24 px high, the indent is 12 px a level, folding takes 140 ms, the scrollbar is 5 px wide.
- Icons are our own drawings, each with a colour per theme and a contrast of at least 3:1.
- With animations off (`motion.enabled == false`) nothing fades or folds.
- The filter never sends a request to a server.
- What a click, double click, right click and the arrow keys do without a filter does not change.
- Before every commit: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`
  and `cargo test --workspace --locked` pass. Commits get a short imperative subject and the attribution line.
- Tests go through `crates/datadam/tests/window/mod.rs` (`Window`), and never read the time themselves.

## Review Focus

- A refresh, or a disconnect, while the user is scrolled far down: the view shows rows, never an empty panel. (Task 4)
- Two databases with the same name in two connections: folding, lines and rows at the top stay apart. (Task 3)
- A list that arrives while its database was closed again: it stays closed. (Task 3)
- A name longer than the panel, in the narrowest panel: it is shortened, and the version, count and mark stay whole. (Task 2)
- A filter with spaces around it, or with `%` and `_`: trimmed, and taken as plain text. (Task 6)

---

### Task 1: The icons

**Files:** create `assets/icons/{mysql,mariadb,postgres,database,table,view,caution,lock}.svg` and
`crates/datadam/src/ui/icon.rs`; modify `Cargo.toml` (iced feature `svg`), `Cargo.lock`,
`ui/{mod,driver_icon,style}.rs`; test `tests/new_connection_app.rs` and wherever `"My"`, `"Ma"` or `"Pg"` is looked up
(`run_guard_app`, `place_app`, `question_app`, `connection_app`).

**Interfaces, produced:**
- `icon::Icon { MySql, MariaDb, Postgres, Database, Table, View, Caution, Lock }`, with `Icon::ALL` and
  `Icon::color(self, &Theme) -> Color`.
- `icon::icon<'a, M: 'a>(icon: Icon, size: f32, alpha: f32) -> Element<'a, M>`, a container with the id `Icon::id(self) -> Id`.
- `driver_icon(kind) -> Element` keeps its signature; `driver_icon::WIDTH` becomes 20.

- [ ] Copy the three SVGs from `docs/superpowers/specs/2026-12-31-navigator-look/`. Draw the other five in the same
  style: `viewBox="0 0 32 32"`, no fill, stroke 2.6, round ends. The database is a cylinder with two bands, the table
  a grid with a header, the view an eye.
- [ ] Write the failing tests: in `icon.rs`, `every_icon_is_readable_in_both_themes` (`relative_contrast` with the
  background is at least 3.0 for `Icon::ALL` in Light and Dark), and `the_database_types_have_their_own_colour`. In
  `new_connection_app.rs`, `the_navigator_shows_the_type_as_an_icon` finds `Icon::id` for each `DriverKind`.
- [ ] Implement. Start from these colours (dark / light): MySQL `74c7ec`/`0b7fa8`, MariaDB `eba0ac`/`b8476a`, Postgres
  `89b4fa`/`3f63c8`, database `f9e2af`/`94660a`, view `94e2d5`/`0f766e`; table and lock the weak text colour; caution as
  `style::caution_text`. Embed the files with `include_bytes!` and keep one `svg::Handle` each in a `LazyLock`.
- [ ] Look at pictures of the navigator, tabs, New connection menu and connection form in both themes.
- [ ] Run the checks and commit: "Draw an icon of our own for each type of database".

### Task 2: The rows and the status

**Files:** modify `ui/{navigator,anim,style}.rs`, `crates/datadam-core/src/domain/model.rs`; create
`ui/row_light.rs` and `tests/navigator_app.rs`.

**Interfaces, produced:**
- `ServerInfo::number(&self) -> &str`: the version up to the first character that is not a digit or a dot.
- `anim::status_badge(icon, dot: Dot, since, motion, behind: Color) -> Element`: the icon with an 8 px dot at the bottom
  right and a 2 px ring in `behind`; `Dot::Disconnected` draws no dot and the icon at half strength.
- `row_light::row_light(content) -> Element`: a soft background while the mouse is over it, also when the rows scroll
  under a still mouse. It is a widget because a container does not know about the mouse.

- [ ] Write the failing tests. Core: `number` gives `11.4.5` for `11.4.5-MariaDB`, `8.0.42` for `8.0.42-0ubuntu0.22.04.1`,
  `17.2` for `17.2 (Debian 17.2-1)`, and all of it when it does not start with a digit. In `navigator_app.rs`:
  - `a_connection_shows_its_version_and_no_line_below`
  - `a_database_counts_its_tables_and_views_once_loaded`
  - `the_tooltip_of_the_icon_names_type_version_and_status`, for all four statuses
  - `each_level_is_12_further_in`, on the x of the icons, with a table 8 px right of its database's icon
  - `a_long_name_keeps_the_version_and_the_mark_whole`, in the smallest window; this replaces the mark's part of
    `a_long_name_stays_on_its_row_and_keeps_the_mark_visible`, as the mark is now at the right
  - `the_selection_spans_the_row`, on pixels at the left edge
- [ ] Implement, and remove the version line, `▣`, `▦`, `◫` and the 16 px `INDENT`. Marks in `ui/place.rs` stay as they are.
- [ ] Look at pictures in both themes. Run the checks and commit: "Show more of the tree in less width".

### Task 3: The flat list and folding

**Files:** create `app/tree.rs`; modify `app/{mod,navigator,keys,responses,actions,state}.rs`, `ui/navigator.rs`; test in
`app/tree.rs`, `tests/{keyboard_app,navigator_app}.rs`.

**Interfaces, produced:**

```rust
pub const ROW: f32 = 24.0;
pub enum RowKind { Node(Node), Busy(&'static str), Note(&'static str), Error(String), Retry(ConnId) }
pub struct TreeRow { pub kind: RowKind, pub depth: usize, pub parent: Option<Node>, pub top: f32, pub height: f32, pub shown: f32 }
pub struct Tree { pub rows: Vec<TreeRow>, pub height: f32 }
pub struct Fold { pub from: f32, pub at: Instant }   // App::folds: HashMap<Node, Fold>, replaces App::toggled
impl App {
    pub fn tree(&self, width: f32) -> Tree;       // as it is now, in the middle of folding too
    pub fn is_open(&self, node: &Node) -> bool;   // the only reader of `expanded` outside `toggle`
    pub fn folded(&self, node: &Node) -> f32;     // 0 closed, 1 open
}
```

`shown` is how much of the height is not cut off by a list that folds. The children of a node take `folded` times their full
height; the rows past that have `shown == 0` and are left out. Lists can fold inside a list that folds.

- [ ] Write the failing unit tests in `tree.rs`:
  - `rows_follow_each_other_without_gaps`
  - `halfway_a_fold_the_list_has_part_of_its_height`, and the rows below it start there
  - `a_click_halfway_turns_around_from_there`: `folded` is the same right before and after the second toggle
  - `a_list_folds_every_time_it_opens`: open, close, open, with `folded < 1` after each
  - `a_loaded_list_folds_open`, and `a_list_that_arrives_for_a_closed_database_stays_closed`
  - `without_animations_a_list_is_there_at_once`
  - `an_error_is_at_most_three_lines`, with `text_width::shorten_lines`
  - `databases_with_the_same_name_in_two_connections_fold_apart`
- [ ] Implement `tree.rs` with the 140 ms ease-out of `anim`. Make `navigator_nodes` take its nodes from the rows, without
  folding, so the keys act on where the tree is going. The tests of `keyboard_app.rs` pass unchanged.
- [ ] Draw `ui/navigator.rs` from `App::tree`. Remove `STAGGER_*`, `databases_loaded`, `tables_loaded` and
  `Motion::staggered` when nothing uses them. The arrow turns with `folded`. An error has all its text in a tooltip.
- [ ] Draw the lines: 1 px, under the middle of the arrow of each open node, over all rows below it. Brighter for the parent of
  the selected row, or for the selected node itself when it is open. Test: `the_line_of_the_selected_level_is_brighter`.
- [ ] Look at frames at 0, 35, 70 and 140 ms. Run the checks and commit: "Fold lists open and closed, every time".

### Task 4: Only the rows in view

**Files:** modify `app/{mod,message,keys,navigator,tree}.rs`, `ui/navigator.rs`, `ui/focus.rs`; test `tests/navigator_app.rs`.

**Interfaces, produced:**
- `Message::NavigatorScrolled(scrollable::Viewport)`; `App::nav_view: NavView { pub top: f32, pub size: Size }`.
- `Tree::in_view(&self, top: f32, height: f32) -> Range<usize>`.
- `App::reveal_selected(&self) -> Task<Message>`, from the rows, replaces `ui::navigator::reveal_selected`.
  `scroll_to_show` moves to `ui/focus.rs`, which uses it too.

- [ ] Write the failing tests:
  - `only_the_rows_in_view_are_drawn`: with 5,000 tables, `Window::texts` has fewer than 100 of them
  - `the_wheel_reaches_the_last_table`
  - `arrow_keys_keep_the_selection_in_view`, down through 200 tables and up again
  - `a_shorter_list_never_leaves_the_panel_empty`: scrolled to the end, then a refresh, and then a disconnect
- [ ] Implement: a space above and below the rows in view keeps the height, and a few extra rows on each side hide the frame
  that the scroll position is behind. Limit `top` to what the tree's height allows before using it.
- [ ] Run the checks and commit: "Draw only the rows of the navigator that are in view".

### Task 5: The scrollbar and the rows that stay

**Files:** create `ui/thin_scroll.rs`; modify `app/tree.rs`, `ui/{navigator,tab_strip,mod}.rs`; test `tests/navigator_app.rs`.

**Interfaces, produced:**
- `thin_scroll(content: scrollable, animate: bool) -> Element`: hides iced's scrollbar and draws one of 5 px over the right
  edge. It shares `COMES` and `STAYS` with `tab_strip.rs`; move those and the coming and going of the bar to `thin_scroll.rs`.
- `Tree::pinned(&self, top: f32) -> Vec<(usize, f32)>`: the rows that stay at the top, and where. At most a connection
  and a database; the next row of the same or a higher level pushes them up.

- [ ] Write the failing tests:
  - `the_scrollbar_comes_with_the_mouse_and_goes_without`, `it_shows_while_scrolling`, `it_can_be_dragged`,
    `a_tree_that_fits_has_none`, on pixels
  - `the_rows_do_not_move_when_the_scrollbar_comes`
  - unit: `pinned` at the top of the tree is empty; inside a database it is both; at its last table the next database pushes it out
  - `a_row_that_stays_folds_its_list_on_a_click`, after which that row is in view
  - `the_selection_is_never_behind_the_rows_that_stay`, with Up through 200 tables
- [ ] Implement. The rows that stay are drawn over the tree by the same function as the others, on an opaque background.
  `reveal_selected` counts them: 48 px for a table, 24 px for a database.
- [ ] Look at pictures in both themes. Run the checks and commit: "Keep the database in view while its tables scroll".

### Task 6: The filter

**Files:** modify `app/{mod,message,keys,shell,navigator,tree}.rs`, `ui/navigator.rs`; test `tests/navigator_app.rs`.

**Interfaces, produced:**
- `Message::{NavigatorFilter(String), FocusNavigatorFilter, NavigatorKey { key: key::Named, in_filter: bool }}`.
- `App::nav_filter: String` and `App::filter_folded: HashSet<Node>` (folded by hand, emptied when the text changes).

`is_open` with a filter: not in `filter_folded`, and in `expanded` or with a loaded table that matches below it.

- [ ] Write the failing tests:
  - `it_shows_tables_and_views_with_the_text_in_any_case`, and `the_count_says_3_of_29`
  - `spaces_around_it_do_not_count_and_percent_is_plain_text`
  - `matches_show_in_a_closed_database_and_a_closed_connection`
  - `a_loaded_database_without_a_match_is_hidden_and_one_not_loaded_stays`
  - `folding_by_hand_lasts_until_the_text_changes`
  - `clearing_brings_back_what_was_open`, `clearing_keeps_the_selected_table_in_view` in a database that was closed, and
    `what_was_loaded_meanwhile_stays_open`
  - `it_asks_the_server_for_nothing`, with the requests of the testing ports
  - `ctrl_f_goes_to_the_field_only_from_the_navigator`; `down_goes_to_the_first_match_and_leaves_the_field`;
    `escape_clears_and_then_leaves`; `tab_goes_to_the_next_pane`
  - `nothing_found_says_so`: "No loaded table matches"
- [ ] Implement. `ui::focus::which_focused` tells whether the field has the focus, as `TabInData` does. In the field only Down does
  something in the tree. Escape comes last in `App::escape`: it clears the text and focuses the field again, as iced already
  took the focus. Changes of the filter do not fold; the tree is there at once.
- [ ] Look at pictures in both themes. Run the checks and commit: "Filter the tables in the navigator".

### Task 7: Documents, D2 and the pull request

**Files:** modify `README.md`, `ARCHITECTURE.md`, `CHANGELOG.md`, `docs/screenshot.png`.

- [ ] README: the navigator's icons, the filter and Ctrl+F in the keyboard part. ARCHITECTURE: `ui/icon.rs` and `assets/icons/` in the
  row about adding a driver. CHANGELOG: lines "(by Tim Fennis)" under a new `## 0.8.0`; do not change the version of the crates.
- [ ] Compare a release build before and after: the size of the program, and scrolling and folding with 5,000 tables.
  Give both numbers in the pull request.
- [ ] Commit: "Describe the new navigator".
- [ ] On a branch `navigator-letter-tiles`, from here: one commit in which `driver_icon` draws D2, as in
  `docs/superpowers/specs/2026-12-31-navigator-look/d2.png`: a 24×18 tile, radius 4, the letters bold at 11 px in the icon's
  colour, the background at 15% and the border at 50% of it. Its tests pass too.
- [ ] Make four pictures of the real app, with the same made-up shop data: D4 and D2, each light and dark. No real connections.
- [ ] Ask Tim before pushing. Then one pull request to `suard/datadam` with the four pictures side by side, the question
  which icons Suard prefers, and the name of the D2 branch.
