<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/datadam-logo-dark.png">
    <img alt="Datadam" src="assets/logo/datadam-logo-light.png" height="72">
  </picture>
</h1>

A lightweight database tool in Rust, inspired by DBeaver.
For **MySQL**, **MariaDB** and **PostgreSQL**.

![Screenshot](docs/screenshot.png)

## Installing on macOS

For Macs with Apple Silicon. Datadam needs macOS 13 or newer; only macOS 26 is tested.

1. Download `Datadam-<version>-macos-arm64.zip` from the
   [releases page](https://github.com/suard/datadam/releases) and open it.
2. Move `Datadam.app` to your **Applications** folder with Finder. From another place, such as
   Downloads, macOS may run a read-only copy that cannot update itself.
3. Open Datadam. It is not signed with an Apple Developer ID, so macOS blocks it the first time. Choose
   **Done**, not *Move to Trash*. Then go to System Settings > Privacy & Security, scroll down, choose
   **Open Anyway** and confirm with your password. That button is there for about an hour after you
   tried to open Datadam.

On other systems, or for an Intel Mac, [build it yourself](#building-and-running).

### Updating

Datadam looks for a new version every time it starts, once a day while it stays open, and when you
choose Help > Check for updates…. A strip under the menu bar then offers it. **Update** downloads,
checks and installs it; the new version runs after a restart, and Restart now asks first when a
transaction is still open. Datadam gets updates from GitHub, which sees your IP address and your
version of Datadam, and nothing about your databases.

- Help > Check automatically (on by default) is the check at the start and the daily one. With it off,
  Datadam only looks when you choose Check for updates….
- Help > Update automatically (off by default) downloads a new version as soon as a check finds one, and
  installs it when you quit, or at the next start. It needs Check automatically to work by itself. It
  never closes Datadam while you work.
- **After an update macOS may ask for your keychain password once**: Datadam has no Apple Developer
  ID, so macOS sees every version as another program. Choose *Always Allow*; that lasts until the
  next update. With *Allow* it asks again at the next start. A password that was saved with version
  0.3.0 or older asks once more, when you first use it. macOS may also ask again whether Datadam may
  use the local network.
- If macOS stops the update, allow Datadam under System Settings > Privacy & Security >
  App Management.
- If Datadam says that you may not change the folder it is in, you cannot update it there. Ask an
  administrator to install the new version, or move Datadam to a folder of your own, such as
  `Applications` in your home folder.
- Updating works only in `Datadam.app`, not in a program you built with `cargo`.
- Settings are in `settings.json`, beside `connections.json` in
  `~/Library/Application Support/dev.datadam.datadam/`. An update keeps both files. A value in
  `settings.json` that means nothing gets its default, and Datadam names it when it starts. When the
  whole file can't be read, Datadam says so and starts with the defaults; the file is kept as
  `settings-unreadable-<time>.json` once you change a setting.
- **An older Datadam that you built yourself can lose your connections.** Builds of the source
  from before 28 December 2026 that cannot read `connections.json` start with an empty list and
  overwrite the file at the next save. Copy the file first. Every released version keeps a file it
  cannot read, as `connections-unreadable-<time>.json` in the same folder.

### Going back to the previous version

An update keeps the version it replaced until the new one has started. If the new version does not
start, put the old one back. For a Datadam in Applications:

1. In Finder, choose Go > Go to Folder… and enter `/Applications/.datadam-update/previous`.
2. Move the `Datadam.app` in that folder to Applications, and choose *Replace*.
3. Open it, and turn Help > Update automatically off. Otherwise it installs the same new version again.
   Turn it on again when there is a newer one.

Once the new version has started, that copy is gone. Then download an older version from the releases
page, put it in Applications, and do step 3 as well.

## What it can do

- **Manage connections**: create, edit, test and delete them (MySQL, MariaDB or PostgreSQL,
  optional TLS).
- **Passwords kept safe by the system keychain**: Windows Credential Manager, or the Secret Service
  on Linux (GNOME Keyring, KWallet, KeePassXC). On macOS they are encrypted in `passwords.json`, next
  to `connections.json`, and the key is in the Keychain. They are never in a file in
  readable form. Without a keychain (e.g. over SSH or on a bare window manager) Datadam asks for the
  password when connecting and keeps it for the session only. Untick "Save password" to be asked
  every time. For an account without a password, leave the question empty: Datadam remembers that once
  it is connected.
  The connections themselves are in `connections.json`: in
  `~/Library/Application Support/dev.datadam.datadam/` on macOS and `~/.config/datadam/` on Linux; on
  Windows in the default config directory.
- **Keyboard control** of the connection dialog and popup menus: Tab, Shift+Tab, Up and Down
  move between fields, Left and Right choose the type and mode, Space ticks a checkbox, Enter
  saves (or presses the focused button) and Esc closes. In a menu Right or Enter opens a
  submenu, such as File > New connection, and Left closes it. In the menu bar Left and Right go to
  the menu next to it. A question about open transactions starts on Cancel; Tab goes to the other
  button, and Enter or Space presses it.
- **Keyboard control of the main window**: Tab and Shift+Tab move between the navigator, the
  SQL editor and the result grid; the active pane has a coloured border (a click makes a pane
  active too). In the grid the arrow keys move the selected cell and Shift+arrow grows the
  block. In the navigator Up and Down move, Right expands, Left collapses or goes up,
  Enter opens a table, and Cmd/Ctrl+F goes to the filter: Down leaves it for the first match,
  and Esc clears it. In the SQL editor Tab indents; Esc leaves the editor.
- **Connection modes**: *Read only* refuses writing SQL (before anything is sent) and row
  edits, and makes every session read-only on the server too (`SET SESSION TRANSACTION READ
  ONLY`, or `default_transaction_read_only` in PostgreSQL) so it refuses what slips through.
  *Cautious* asks for confirmation, naming the connection, before SQL or a row edit changes
  data. *Normal* does neither. A new connection to a server that is not on your own computer
  starts as *Cautious*, until you choose a mode yourself. That goes by the host you type, so an
  SSH tunnel to a production server looks local: choose the mode yourself there. On every connection, an `UPDATE` or
  `DELETE` without a `WHERE` asks for confirmation first, because it hits every row of its
  table. This is a guard against mistakes, not a security boundary: for real protection give
  the database user read-only grants.
- **Always the connection in view**: a bar above every tab names the connection, the database, the
  table and the server, with the mode when it is not *Normal*. Each tab has the connection's name
  too, and so has every window that changes data. An SQL tab on MySQL or MariaDB without a chosen
  database shows where its session really is, also after a typed `USE`.
- **Database Navigator**: connection → databases → tables/views, loaded lazily when expanded.
  The field above it keeps the tables and views with some text in their name. It only looks in
  what is loaded.
  An icon shows the type of each connection: a dolphin (MySQL), a seal (MariaDB) or an elephant
  (PostgreSQL).
  The dot on it is the status: green is connected, amber is connecting and red is failed. Without a
  connection the icon is dimmed. While you scroll, the rows of the database and the connection you
  are in stay at the top.
  The + makes a new connection, as File > New connection does.
  For PostgreSQL the middle level lists the schemas of the one database you connect to.
  Right-click for context menus, double-click a table to open its data.
- **SQL editor** with syntax highlighting and a choice of default database (PostgreSQL: schema).
  - **Results show at once, and grow as you scroll**: the first rows are there while the rest comes
    in. Datadam asks for 1,000 rows, and for more when you scroll towards the end, so a query on a
    big table is quick; your own `LIMIT` is the only one to think of. For more rows it runs the query
    again, so without an `ORDER BY` they can change place. It only does this for a single query that
    reads and calls no other functions than the usual built-in ones. All else runs once, and in
    full on the server: a script shows the first 1,000 rows of each result, another statement up to
    100,000. That goes for a query with a function of your own too, or with one that does something,
    such as `NEXTVAL`: Datadam can't see what it changes.
    The second time is in a read-only transaction of its own, so a view that changes something is
    refused and your rows stay. Nothing runs again while your transaction is open (commit or roll
    back to load more), nor, without a chosen database, after the server closed the tab's session.
  - `Ctrl+Enter`: the selection, or else the statement under the cursor (like DBeaver)
  - `Ctrl+Shift+Enter`: the whole script; each statement gets its own result tab
  - **Suggestions while you type**: tables, columns, functions and keywords that fit the place in
    the query, from the real schema. After `JOIN` the tables with a foreign key to yours come
    first, and after `ON` the whole condition. It also knows aliases, subqueries and `WITH`.
    `Tab` or a click inserts, the arrow keys choose, and `Escape` closes the list. `Enter` inserts
    once you chose with the arrow keys, or opened the list yourself with `Ctrl+Space` or
    `Alt+Escape`, which works anywhere; otherwise it is a new line.
  - `Cmd/Ctrl+Z` undoes, word by word; `Cmd/Ctrl+Shift+Z` or `Cmd/Ctrl+Y` does it again
  - **Transactions per tab**: every SQL tab has its own database session. In *Manual commit*
    (the default, toggle in the toolbar) the first run that changes data opens a
    transaction; the toolbar then shows *Uncommitted: N* with Commit and Rollback. Reads
    never open one, and your own `BEGIN` / `COMMIT` work across runs too. DDL such as
    `ALTER TABLE` commits the open transaction implicitly in MySQL and MariaDB; the log says
    so. PostgreSQL can roll DDL back, so there it opens a transaction and waits for Commit
    like any other change. Closing the tab, disconnecting, deleting the connection,
    saving changes to it that need a new connection, or quitting with an open transaction
    asks first (and rolls back).
    Row edits in the data viewer are committed right away, outside the tab's transaction.
- **Errors that point at the mistake**: when the server refuses your SQL, Datadam shows what kind of
  mistake it is and marks it in the SQL, with a tip for common ones such as `==`, a comma too many, a
  misspelled keyword or a quote that is not closed. Copy gives all that the server said.
- **Data viewer** per table with `WHERE`, `ORDER BY` and `LIMIT`. Type behind the keyword in the field;
  it has the colours of the SQL editor and the same keys for undo. `Enter` loads the rows, and `Tab`
  goes to the next field. Suggestions work as in the SQL editor, with the columns of the table:
  `Tab` inserts one, and `Enter` does once you chose it with the arrow keys.
  What you typed but did not run yet says so below its field and at the rows, which are still those
  from before.
- **Edit, add, duplicate and delete rows** in the data viewer: double-click a row (or
  right-click → Edit row…) to open it in a form, with a NULL checkbox per nullable column and
  the SQL shown before you save. The row is fetched again in full, so long values are never
  written back truncated. Each save is one parameterized statement matched on the primary
  key; tables without a primary key, views and binary columns are read-only.
  Boolean columns (`tinyint(1)`, or `boolean` in PostgreSQL) get a checkbox; `DATE`, `TIME`,
  `DATETIME` and `TIMESTAMP` columns get a 📅 button that opens a calendar and time picker,
  except PostgreSQL types with a time zone. You can always type the value by hand as well.
- **Sort by clicking a column header**: ascending, descending, then off. In the data viewer
  this sets `ORDER BY` and reloads, so it holds beyond the row limit; in SQL results it sorts
  the fetched rows (numbers by value, `NULL` first). The icon at the right of each header shows
  the order: two triangles when the column is not sorted.
- **Tables load without a flash**: when you sort, filter or refresh, the rows stay in view until
  the new ones are there. A refresh stays at the same row, and every tab keeps its place.
- **Tabs** that do not fit scroll with the mouse wheel, or with the thin scrollbar above them. The
  active one comes into view when you go to it.
- **Structure** per table: columns, indexes, DDL (`SHOW CREATE TABLE`; for PostgreSQL
  rebuilt from the catalog) and **Info**: the estimated row count (with a button to count
  exactly), data and index size, next auto increment, engine, collation and dates, as far as
  the server keeps them. The data viewer shows the estimate next to the number of loaded rows.
- **Result grid** with virtual scrolling, NULL display, BLOB preview and copying
  (cell, row or everything as TSV). Numbers are at the right and other values at the left; the
  row numbers stay in view when you scroll to the right. A value that is cut off in its cell shows in
  full in a popup under the mouse.
- **Select cells like a spreadsheet**: click, drag or Shift+click a block; click a row number
  for the whole row; Cmd/Ctrl+A selects everything, Esc clears it. Cmd/Ctrl+C copies the
  selection as TSV (pastes into Excel or Numbers).
- **Export** the selection or all rows as CSV, TSV, Markdown, JSON, SQL `INSERT` statements or an
  HTML table, with a preview: copy it, or save it via the system save dialog. When not all rows of a
  query are loaded, the export runs it again and writes every row, up to your own `LIMIT`. A table tab
  does so too: you get all rows of the table, or all that match WHERE, however low *Limit* is. That is
  for the WHERE and ORDER BY of the rows in view, not for what you typed and did not load yet. *Copy
  all* in the menu of a result does the same. When the query can't run again, both take the loaded
  rows and say that there are more, or can be. A file you replace stays as it was until the export is
  complete. Closing the tab or the connection stops an export of all rows. *Copy all* of a table with
  more than about 100,000 rows asks first, as they all go through the memory. A selection, and a
  result that is loaded whole, are exported as loaded, with long values cut at 10,000 characters.
- **Follow foreign keys**: values of a foreign key column get a `↗`. Click it (or
  Cmd/Ctrl+click the cell, or use the cell menu) to see the row it refers to in a small
  window; follow keys in that row further, go back with `←`, or open the table filtered
  on that row. The back and forward buttons on the side of a mouse work here too, and
  outside the small window they go through the tabs and table filters you looked at
  before. Foreign keys are read per database (PostgreSQL: per schema) the first
  time they are needed; Refresh reloads them.
- **Show relations** in the menu of a row in the data viewer draws that row with the rows
  it refers to on its left and the rows that refer to it on its right, in a tab of its own.
  Click a row to see what is related to that one, and click again to fold it in; the arrow
  keys and Enter work too. The drawing only reads. Every lookup stops after 10 seconds, so
  a big table without an index does not hold up the rest.
- A MySQL or MariaDB server is recognized on connect (`VERSION()`), so you get a notice
  when a "MySQL" connection is actually a MariaDB server (or the other way round).
- Light and dark theme, or follow the system (View menu). Datadam remembers what you choose in this
  menu.
- **Monospaced table font** (View menu): a result, with its column names, in the font of the SQL
  editor.
- **Updates itself** on macOS, when you ask it to or automatically (Help menu); see
  [Updating](#updating).
- **Visible progress everywhere**: connection status dots, spinners and progress lines while
  connecting, loading or running a query (with elapsed time), toasts when work finishes or
  fails, flashes and shakes on new results of SQL and errors, and a pulsing dot on background tabs
  with new results. Turn the animations off under View → Animations.

## Fonts

The UI uses [Inter](https://rsms.me/inter/) and code uses
[JetBrains Mono](https://www.jetbrains.com/lp/mono/). Both are bundled in `assets/fonts`
(SIL Open Font License, see the license files there), so the app looks the same on every
platform. Text sizes come from one type scale in `ui/style.rs` (`style::size`).

## Logo

`assets/logo/datadam-icon.svg` is the source of the icon: a database whose lower layers hold
water, a dam for data. The PNGs and the raw 128×128 RGBA window icon are rendered from it,
e.g. `rsvg-convert -w 128 -h 128 datadam-icon.svg | magick - -depth 8 rgba:datadam-icon-128.rgba`.

The icon of the macOS app, `datadam.icns`, is made with (in `assets/logo`):

```bash
mkdir datadam.iconset
for size in 16 32 128 256 512; do
  rsvg-convert -w $size -h $size datadam-icon.svg -o datadam.iconset/icon_${size}x${size}.png
  rsvg-convert -w $((size * 2)) -h $((size * 2)) datadam-icon.svg -o datadam.iconset/icon_${size}x${size}@2x.png
done
iconutil -c icns datadam.iconset
rm -r datadam.iconset
```

## Building and running

You need a current stable [Rust](https://rustup.rs) (on a Mac also Apple's command line tools:
`xcode-select --install`) and a copy of this repo. Datadam does not update a program you built this way:
get the new source and build again.

```bash
cargo run --release
```

On Linux you need the usual runtime libraries for a GUI (X11 or Wayland, plus
`libxkbcommon` and a GPU driver or Mesa).

To install it on Linux and add it to your application menu (GNOME, KDE, and launchers such as fuzzel
or rofi in `drun` mode):

```bash
cargo install --locked --path crates/datadam
./install-linux.sh
```

The script only writes a desktop entry and an icon in `~/.local/share`. Give it a path if the program
is somewhere else, and `--uninstall` to remove both files again.

## Testing

```bash
cargo test --workspace
```

GitHub runs the format check, clippy and these tests on Linux at every push (`ci.yml`); the tests that
need macOS run there at each release (`release.yml`), except the two that are skipped without
`DATADAM_TEST_UPDATE`: a whole update (see below) and starting the app again after one.

Integration tests against real servers (skipped without `DATADAM_TEST_PORT` or, for
PostgreSQL, `DATADAM_TEST_PG_PORT`):

```bash
docker run -d --name dd-mariadb -e MARIADB_ROOT_PASSWORD=secret -p 3307:3306 mariadb:11
docker run -d --name dd-mysql   -e MYSQL_ROOT_PASSWORD=secret   -p 3308:3306 mysql:8.4
DATADAM_TEST_PORT=3307 DATADAM_TEST_PASSWORD=secret cargo test -p datadam-mysql --test mysql_integration
DATADAM_TEST_PORT=3308 DATADAM_TEST_PASSWORD=secret cargo test -p datadam-mysql --test mysql_integration
# The app itself, when the server closes the session of a tab: also on both ports.
DATADAM_TEST_PORT=3307 DATADAM_TEST_PASSWORD=secret cargo test -p datadam --test idle_session_app
# What a second run must not do, in the app: also with the two PostgreSQL variables below.
DATADAM_TEST_PORT=3307 DATADAM_TEST_PASSWORD=secret cargo test -p datadam --test run_again_app
# That the server stops too when an export is stopped: with the same variables.
DATADAM_TEST_PORT=3307 DATADAM_TEST_PASSWORD=secret cargo test -p datadam --test stop_export_app
# One test needs a second server, and a first one with a socket path that is free on your computer
# (`docker run … mysql:8.4 --socket=/tmp/dd-test-a.sock`): set DATADAM_TEST_OTHER_PORT for it too.

docker run -d --name dd-postgres -e POSTGRES_PASSWORD=secret -p 127.0.0.1:5433:5432 postgres:17
DATADAM_TEST_PG_PORT=5433 DATADAM_TEST_PG_PASSWORD=secret cargo test -p datadam-postgres --test postgres_integration
```

`DATADAM_TEST_PG_HOST`, `_USER` and `_DATABASE` are read too. The TLS test needs a server with a
self-signed certificate, and `DATADAM_TEST_PG_TLS=1`:

```bash
openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj /CN=localhost -keyout server.key -out server.crt
docker cp server.key dd-postgres:/var/lib/postgresql/data/
docker cp server.crt dd-postgres:/var/lib/postgresql/data/
docker exec dd-postgres sh -c 'cd /var/lib/postgresql/data && chown postgres server.* && chmod 600 server.key'
docker exec dd-postgres psql -U postgres -c 'ALTER SYSTEM SET ssl = on' -c 'SELECT pg_reload_conf()'
```

Round trip through the real OS keychain (writes and removes a temporary entry):

```bash
DATADAM_TEST_KEYCHAIN=1 cargo test -p datadam-infra --test keychain
```

A whole update, from 0.1.0 to 0.2.0, on a Mac with Apple Silicon. It builds Datadam twice, which
takes a minute or more. Datadam opens windows and comes to the front by itself, so do not type
meanwhile: it would end up in Datadam. The test uses a temporary home folder, app folder
and signing key, and a server on this Mac. It leaves its build of about 1.1 GB in
`target/tmp/update-end-to-end`, which makes the next run faster; you can delete that folder:

```bash
DATADAM_TEST_UPDATE=1 cargo test -p datadam-release --test update_end_to_end
```

## Releasing

A release is for macOS on Apple Silicon only.

Once, before the first release:

1. Make sure this repo has its final name and is public. Datadam downloads updates without logging in,
   and on most GitHub plans step 4 needs a public repo. Then check the address in `RELEASES_URL` in
   `crates/datadam-core/src/domain/update.rs`, and in [Installing on macOS](#installing-on-macos).
   Installed apps keep looking at that address.
2. Make the key that signs updates, in a folder outside the repo:
   `cargo run -p datadam-release -- keygen --out <dir>`. Add the public key it prints to
   `crates/datadam-infra/update-key.pub` and commit that.
3. Store the file `datadam-update.key` in a password manager.
4. On GitHub, make an environment `release` that only tags `v*` can use, **with yourself as
   required reviewer** (leave "Prevent self-review" off, or you cannot approve your own release), and
   give it the key:
   `gh secret set DATADAM_UPDATE_KEY --env release < <dir>/datadam-update.key`. GitHub runs the
   workflow as it is in the tagged commit, so without your approval anyone who can push a tag could
   read the key. For the same reason, add a tag ruleset for `v*` that lets only you create, change
   and delete those tags.
5. Delete the file.

**Losing the key** means installed apps can never update again: everyone has to download the next
version by hand. **Leaking it** means that whoever has it, and can also publish a release here, can
install any program on the Macs of everyone who uses Datadam.

**Replacing the key** takes more than one release, because an installed app knows only the keys it was
built with, and looks only at the latest release. Add the new public key to `update-key.pub` and
keep the old one. Go on signing with the old key for at least one release, until everybody has
installed one that lists both. Only then sign with the new key, and remove the old one. Whoever
skipped those releases has to download the next version by hand once. `sign` cannot warn about this:
it knows only the current key file.

For each release:

1. Set `version` in `Cargo.toml` (three numbers, such as `0.2.0`), and add a section `## <version>` to
   `CHANGELOG.md`. For the first release, 0.1.0, both are there already. Then run
   `cargo run -p datadam-release -- check --tag v<version>`: it says what is missing, and updates
   `Cargo.lock`. Commit that file too, or the release build stops.
2. Merge to `main`, with the public key in it, and put the tag on that commit:

   ```bash
   git switch main && git pull
   git tag v<version> && git push origin v<version>
   ```
3. `.github/workflows/release.yml` tests and builds, waits for your approval, signs, and makes a draft
   release. Check that the draft has two files, `Datadam-<version>-macos-arm64.zip` and
   `datadam-macos-arm64.update`, and that the app in the zip opens. Then publish it as the latest release,
   not as a pre-release: from then on Datadam finds it.

**When the workflow fails**, nothing is published. If it was a passing problem, run the failed jobs again.
Otherwise fix it on `main`, delete the draft if there is one, remove the tag with
`git tag -d v<version> && git push origin --delete v<version>`, and do step 2 again. Never reuse the tag
of a release that was published.

**When a published release is bad**, publish a fixed one with a higher version. Datadam never offers an
older version, so deleting the release only stops others from getting it.

The app shows the notes from `CHANGELOG.md`, because those are signed. Editing the text of the draft
changes only the page on GitHub.

To make the files by hand, for when the workflow cannot run, you need a Mac with Apple Silicon and the key
file from your password manager. Do steps 1 and 2 first. Start without a `dist` folder: `bundle` never
replaces an app or zip that is already there. (Build the tool before you give it the key: `cargo run`
would show the key to every program that takes part in compiling.) Publish the zip and the `.update`
file from `dist`, with `notes.md` as the text, and delete the key file again.

```bash
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release -p datadam
cargo build --locked -p datadam-release
./target/debug/datadam-release bundle --binary target/release/datadam --out dist
DATADAM_UPDATE_KEY=$(cat <dir>/datadam-update.key) ./target/debug/datadam-release sign --dist dist
```

## Architecture

Ports and adapters (hexagonal), as a Cargo workspace. The core holds the domain
types, the business rules and the traits (ports) the rules need; everything
that talks to the outside world is an adapter around it. The reasoning is in
[docs/architecture/hexagonal-advice.md](docs/architecture/hexagonal-advice.md);
the rules to follow are in [ARCHITECTURE.md](ARCHITECTURE.md).

```
crates/
├── datadam-core/        no UI, no driver, no I/O
│   └── src/
│       ├── domain/      ResultSet, Cell, ConnectionConfig, …; SQL tokenizer
│       │                (sql), export, foreign key links (fk), SQL text per
│       │                kind of server (dialect)
│       ├── usecase/     run (mode rules), rows (row edits), fk_cache, passwords,
│       │                row_graph (related rows and their places), transaction,
│       │                update
│       ├── ports.rs     Database, Connector, SecretStore, ConfigStore, SettingsStore,
│       │                ReleaseSource, Installer
│       ├── error.rs     DbError, SecretError, ConfigError, UpdateError
│       └── testing.rs   in-memory fakes of the ports (feature test-support)
├── datadam-mysql/       Database + Connector for MySQL/MariaDB (mysql_async)
├── datadam-postgres/    Database + Connector for PostgreSQL (tokio-postgres)
├── datadam-infra/       SecretStore (OS keychain, and on macOS a file
│                        of encrypted passwords), ConfigStore and SettingsStore (JSON files),
│                        ReleaseSource and Installer (updating)
├── datadam-release/     makes the files of a release; never shipped
└── datadam/             the iced app
    └── src/
        ├── main.rs      picks the adapters and starts the application
        ├── app/         UI state, Message and App::update, one module per topic
        │                (grid, query, data, connections, peek, row_graph, …)
        ├── worker.rs    runs port calls as async tasks, off the UI thread
        └── ui/          layout, navigator, tabs, result grid, dialogs, styles
```

Dependencies point inward: the adapters and the app know the core; the core
knows only its own traits. `datadam-core`'s `Cargo.toml` has no iced, driver,
keychain or file-system crate, so such an import does not compile.

- **UI**: [iced](https://github.com/iced-rs/iced) (Elm architecture). The view is a pure
  function of the `App` state; every interaction becomes a `Message` that `App::update`
  handles, calling a use case for any rule. iced has no menus or context menus, so they
  are drawn as an overlay (`stack` + `pin`) at the cursor position recorded by
  `ui::widgets`.
- **Worker**: `Worker::run` turns a `Request` into a future; the app runs it as an iced
  `Task` on the tokio runtime and gets a `Response` back as `Message::Worker`. If a
  connection is not open yet, `App::dispatch` connects first and queues the request.
- **Drivers**: everything goes through the `Database` and `Connector` ports. Adding a
  database (SQLite, …) means: a new adapter crate implementing both, a variant in
  `DriverKind`, its SQL in a `Dialect` (quoting, tokenizer, guards, transactions), and a
  connector in `DriverConnector`, filled in by `main.rs`.

### Rules for contributors

The rules, and where a change goes, are in [ARCHITECTURE.md](ARCHITECTURE.md). Read it before you add a
crate, a dependency or a new kind of I/O.

## Known limitations of PostgreSQL

- A connection is to one database; leave it empty for the one named after the user. Add a
  connection for each other database.
- Connect straight to the server where you can. Behind PgBouncer, use session pooling
  (`pool_mode = session`) with `ignore_startup_parameters = options`: without that PgBouncer
  refuses the connection, and transaction pooling does not work. Datadam sets what it needs
  again after connecting, so *Read only* is enforced by the server there too.
- With a schema chosen in a SQL tab, only that schema is searched. Tables, and functions of
  extensions, in `public` then need `public.` in front.
- Use *Auto commit* for what cannot run in a transaction and Datadam does not recognize:
  `CREATE SUBSCRIPTION`, `REINDEX` and `CLUSTER` on a partitioned table, and a procedure that
  commits by itself.
- In *Manual commit*, `SET LOCAL`, `SET CONSTRAINTS`, `LOCK TABLE`, `DECLARE` and `SAVEPOINT` do
  not start a transaction by themselves. Type `BEGIN` first.
- Reading a table waits as long as a tab holds an uncommitted lock on it, for example after an
  `ALTER TABLE` in *Manual commit*. There is no time limit; Commit or Rollback in that tab ends the
  wait. When many reads wait, the navigator waits too.
- A row whose key is of a composite type or `regclass` cannot be opened or edited.
- After `SET standard_conforming_strings = off` the checks before a run misread plain strings with
  a backslash.
- `COPY` from `STDIN` or to `STDOUT` is refused. There is no support for client certificates, Unix
  sockets, `LISTEN`/`NOTIFY` or showing the server's notices.
- `bytea` values are read-only. A value with a NUL character is refused, as PostgreSQL text cannot
  hold one.
- The DDL in the Structure tab is rebuilt, and leaves out the owner, grants, triggers, policies,
  storage options, sequences and the options of a foreign table. For a partition or child table
  it also leaves out changes to inherited columns.
- A result shows the base type of a column with a domain type; the Structure tab shows the domain.
- Text that is not UTF-8 (after `SET client_encoding`) shows as binary, without its real length.

## Known limitations / roadmap

- [ ] Cancelling a running query (`KILL QUERY <id>`).
- [ ] Resizable columns in the result grid.
- [ ] Import (CSV, SQL).
- [ ] SSH tunnel.
- [ ] Query history, and keeping open tabs between sessions.
- [ ] More navigator nodes: routines, triggers, events, users.
- [ ] Extra drivers: SQLite.
