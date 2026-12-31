# Architecture

Datadam uses ports and adapters (hexagonal) as a Cargo workspace. The crate
layout is in the [README](README.md#architecture); why it is built this way
is in [docs/architecture/hexagonal-advice.md](docs/architecture/hexagonal-advice.md).
This file holds the rules that keep the structure intact. Read it before you
add a crate, a dependency or a new kind of I/O.

## The crates in one line each

- `datadam-core`: domain types, use cases and ports. No UI, no driver, no I/O.
- `datadam-mysql`: `Database` and `Connector` for MySQL and MariaDB.
- `datadam-postgres`: `Database` and `Connector` for PostgreSQL.
- `datadam-infra`: `SecretStore` (OS keychain, and on macOS a file of
  encrypted passwords), `ConfigStore` and `SettingsStore` (JSON files),
  `ReleaseSource` and `Installer` (updating Datadam itself), and `ExportFiles`
  (exports that are written while the query runs).
- `datadam-release`: the tool that builds and signs a release, for CI and
  developers. Never part of what users get.
- `datadam`: the iced app. It owns the UI state and wires the adapters in
  `main.rs`.

## Invariants

These hold everywhere. A change that breaks one needs agreement in review
first, and an update to this file.

1. **The core does no I/O and knows no framework.** `datadam-core` depends
   only on `async-trait`, `serde` (derives) and `thiserror`. No iced, database
   driver, keychain, file system or tokio. Its `Cargo.toml` enforces this:
   such an import does not compile.
2. **Dependencies point inward.** The adapters and the app depend on the core.
   The core depends on none of them, and adapters do not depend on each other.
   The release tool may use `datadam-infra`, so that it writes the signed
   release file with the code that reads it. Nothing depends on the release
   tool.
3. **Ports speak domain types.** A trait in `ports.rs` takes and returns types
   from `datadam_core::domain` and errors from `datadam_core::error`, never a
   `mysql_async`, `tokio_postgres`, `keyring` or iced type.
4. **A business rule lives in a use case and has a unit test there.** If the
   answer to "may the user do this?" or "what happens next?" does not depend
   on how it looks on screen, it belongs in `datadam_core::usecase`. The app
   only turns the outcome into UI state.
5. **`App::update` is the only place UI state changes.** Message handlers live
   in `crates/datadam/src/app/`, one module per topic. I/O never runs in
   `update`: it goes to the worker and comes back as a message. The exception
   is saving the two small local files: `save_config` writes
   `connections.json` and `save_settings` writes `settings.json` directly.
   Before the window opens there is no worker yet: `before_start` installs a
   version that waits.
6. **Only `main.rs` picks the adapters.** The worker and the app receive them
   as `Arc<dyn …>` and never name a concrete adapter. `DriverConnector` in the
   app picks one of them by the connection's `DriverKind`, but only `main.rs`
   fills it.
7. **Errors are typed at the core boundary.** Adapters may use `anyhow`
   inside but return `DbError`, `SecretError`, `ConfigError` or `UpdateError`
   through a port.
8. **SQL has a dialect.** Every function that writes or reads SQL text takes a
   `Dialect`, which has no default. A place in the app that uses one has a test
   with a PostgreSQL connection that fails when the dialect is wrong.

## Where does my change go?

| I want to… | Put it in |
|---|---|
| add or change a rule (modes, row edits, validation) | `datadam-core/src/usecase/`, with unit tests |
| add a field or type the whole app shares | `datadam-core/src/domain/` |
| ask the database something new | a method on `Database` in `ports.rs`, implemented in `datadam-mysql` and `datadam-postgres`, faked in `testing.rs` |
| talk to a new outside system | a new port in `ports.rs`, an adapter in `datadam-infra` (or a new crate), wired in `main.rs` |
| change what is on screen | `crates/datadam/src/ui/` |
| react to a click or key | the topic module in `crates/datadam/src/app/` |
| change when Datadam checks, downloads, installs or restarts for an update | `usecase/update.rs` in `datadam-core` |
| change the strip, the Help menu or the restart | `ui/updates.rs` and `app/updates.rs` in `crates/datadam/src/` |
| change how a release is found, downloaded or verified | `releases.rs` and `envelope.rs` in `datadam-infra` |
| change how the app on disk is replaced | `mac_app.rs` in `datadam-infra` |
| change what is in a release | `datadam-release`, and `.github/workflows/release.yml` |
| change how macOS asks Datadam to quit | `platform.rs` in `crates/datadam/src/`; what then happens is in `app/shell.rs` |
| change how many rows a query loads, and when more | `usecase/paging.rs` in `datadam-core` |
| add a setting | a field with a default on `ViewSettings` in `domain/settings.rs` or `UpdateSettings` in `domain/update.rs`; an older `settings.json` lacks it |
| change how SQL is quoted, split or guarded | `domain/dialect.rs` and `domain/sql.rs` in `datadam-core`, for each `Dialect` |
| change what the SQL editor and the `WHERE` and `ORDER BY` fields suggest | `usecase/complete/` in `datadam-core`; the popup is `app/completion.rs` and `ui/completion.rs` in `crates/datadam/src/` |
| change the `WHERE` and `ORDER BY` fields of the data viewer | `app/clause.rs` and `ui/clause_input.rs` in `crates/datadam/src/` |
| change the tree of the navigator | which rows there are and how they fold is `app/tree.rs`, opening and closing by click and keeping the view and the selection in place is `app/navigator.rs`, the filter is `app/filter.rs`, and how they look is `ui/navigator.rs`, all in `crates/datadam/src/` |
| add a database driver | a new adapter crate next to `datadam-mysql`, a `DriverKind`, a `Dialect` if its SQL differs, a field in `DriverConnector`, and its letters in `ui/driver_icon.rs` with a colour in `ui/icon.rs` |

## Testing

- Use cases and domain: unit tests in `datadam-core`, using the in-memory fakes
  in `testing.rs` (`test-support` feature for other crates).
- Adapters: tests in their own crate. Those that need a database server or the real keychain are skipped
  unless their environment variables are set (see the README). The macOS keychain calls are tested on a
  temporary keychain. Those for updating always run, with a local server and temporary folders, and
  never use the internet. Only the one that starts an app needs
  `DATADAM_TEST_UPDATE`.
- A whole update with the real app: `update_end_to_end` in `datadam-release`, skipped unless
  `DATADAM_TEST_UPDATE` is set.
- UI: `iced_test` simulator tests in `crates/datadam/tests/`.

`cargo test --workspace` and `cargo clippy --workspace --all-targets` are
green before every merge.
