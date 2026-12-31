# Navigator look

Status: waiting for approval, 2026-12-31.

## Why

The tree wastes width and looks rough: a loose status dot, letters and squares for icons, a wide
scrollbar, and an animation that only plays the first time a list opens. It should look calm, show
where you are, and stay smooth in a database with hundreds of tables.

`2026-12-31-navigator-look/d4.png` is the mockup Tim chose (D4). Its numbers below are the start;
fine-tune them in screenshots.

## Design

### Rows

- 24 px high. 12 px indent per level instead of 16, and no empty arrow space before a table.
- The highlight of the selected row spans the full width. A row lights up softly under the mouse.
- A thin vertical line under the arrow of every open connection and database, down to its last row.
  The line of the level that holds the selected row is brighter; for a selected connection or database
  that is open, its own line.
- A connection row: arrow, icon, name, and at the right the version and the mark of its mode.
  The version is only the number; the tooltip of the icon gives the type and the version. The separate
  version line goes away. A long name is shortened before the version is.
- A database row has its number of tables and views at the right, once they are loaded.

### Icons

- MySQL a dolphin, MariaDB a seal, PostgreSQL an elephant: simple lines, drawn by us (the SVGs are in
  `2026-12-31-navigator-look/`). The owners do not allow their logos in other apps without
  permission, so ours must not look like those.
- `driver_icon` changes, so they are also in the tabs, menus and dialogs.
- A cylinder for a database, a grid for a table, an eye for a view, also drawn by us. One line style.
- Every icon has a colour for the light and for the dark theme, with a contrast of at least 3:1.
- In the navigator the caution triangle and the read-only lock become icons in the same style. In other
  places they stay as they are.

### Status

A dot on the bottom right of the connection's icon, with a ring in the colour of the row around it.
Green is connected, pulsing amber is connecting, red is failed. Not connected: no dot, and a dimmed icon.
The tooltip of the icon says the status too, so it does not depend on colour. Only in the navigator.

### Folding

- A list folds open and closed in about 140 ms, every time, and the arrow turns along. Rows no longer
  come in one by one.
- A click while it moves turns it around from where it is.
- A list that still has to load shows "Loading…", and folds open when it is there.
- With animations off everything is there at once.

### Scrollbar

About 5 px wide, over the rows, so it takes no width. It fades in when the mouse is over the navigator
or the tree scrolls, and out after that, with the same timing as the scrollbar of the tab strip. It can
be dragged.

### Rows that stay in view

While you scroll through a database, its row and that of its connection stay at the top. They work as
always: click, right click, tooltip. The next database or connection pushes them out. Moving through
the tree with the arrow keys never leaves the selected row behind them.

### Filter

- A field "Filter tables" above the tree.
- It keeps the tables and views with that text in their name, in upper or lower case. It only looks in
  lists that are loaded, and never asks a server for anything.
- While there is text, databases with a match are open, also when they or their connection were closed,
  and loaded databases without one are hidden. Databases that are not loaded stay, as do all
  connections. The number at the right becomes "3 of 29".
- You can still fold by hand. That lasts until the text changes.
- Clearing the field brings back what was open before, with two exceptions: the connection and database
  of the selected row stay open, so it stays in view, and so does what you connected or loaded meanwhile.
- Ctrl+F (Cmd+F on a Mac) goes to the field while the navigator has the keyboard. Down goes to the first
  match. Esc clears the field, and leaves it when it is empty. Tab goes to the next pane.
- When nothing matches: "No loaded table matches".

## How

The tree becomes one flat list of rows, each with a known height. The view, the arrow keys, scrolling
to the selection, the rows that stay in view and the lines all use that list. Only the rows in view are
drawn. An error shows at most three lines, and all of it in its tooltip, so its height is known too.

The icons are SVG files in `assets/icons/`, coloured by the theme. This turns on the `svg` feature of
iced, which adds `resvg` to the app.

In three steps, each complete by itself:

1. The look: rows, icons, status.
2. The flat list, folding, the scrollbar and the rows that stay in view.
3. The filter.

## Not changing

What a click, double click, right click and the arrow keys do; when things load; the order of the rows.
Not now: a filter that loads tables, and remembering what was open.

It fails if a large database scrolls or folds less smoothly than today, or if a keyboard user can lose
sight of the selected row.

## For the pull request

There is one pull request, with all three steps. Suard decides about the icons. It shows screenshots of the real app with D4, and the same
ones with D2 (soft letter tiles: tinted background, thin border, coloured letters), in the light and
the dark theme. D2 (`2026-12-31-navigator-look/d2.png`) only replaces the icons of the three database types;
all else is as in D4. It is one extra commit on a branch of its own, so it can be taken over at once; it is not in
the pull request.

## Approaches

- **Only the rows in view, from a flat list (chosen):** smooth with many tables, and the position of
  every row is known. More work: scrolling to the selection has to be redone.
- The tree as it is, with additions: a smaller change, but every frame of an animation builds every row.

For the icons:

- **SVG files (chosen):** easy to draw and change. The sort icon did without, but was a single icon.
- Drawn in code on a canvas: no extra dependency, but six shapes or more are hard to maintain.
- Fluent emoji from Microsoft: free to use, but too much detail at 20 px.

## Left to the builder

Exact colours, sizes and timing, checked in screenshots in both themes; names and modules; how the rows
that stay in view are drawn.
