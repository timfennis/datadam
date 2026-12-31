//! Data the database port returns: result sets, cells, schema details.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::DriverKind;

/// One row read on its own: its columns and values.
pub type PeekRow = (Vec<ColumnMeta>, Vec<Cell>);

/// One cell in a result set, already converted into something the UI can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Text(String),
    /// Non-UTF-8 data (BLOB etc.); we only keep a hex preview.
    Binary {
        len: usize,
        preview: String,
    },
}

impl Cell {
    /// Order for sorting a result column: NULL first (as in MySQL), then numbers
    /// by value, then other text case-insensitively, then binary data by length.
    /// Grouping by kind first keeps the order total for mixed columns.
    pub fn sort_cmp(&self, other: &Cell) -> std::cmp::Ordering {
        self.sort_key().cmp_key(&other.sort_key())
    }

    fn sort_key(&self) -> SortKey<'_> {
        match self {
            Cell::Null => SortKey::Null,
            Cell::Text(s) => match s.trim().parse::<f64>() {
                Ok(n) if !n.is_nan() => SortKey::Number(n),
                _ => SortKey::Text(s),
            },
            Cell::Binary { len, .. } => SortKey::Binary(*len),
        }
    }

    /// Text as it goes to the clipboard.
    pub fn to_clipboard(&self) -> String {
        match self {
            Cell::Null => "NULL".into(),
            Cell::Text(s) => s.clone(),
            Cell::Binary { preview, .. } => preview.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ColumnMeta {
    pub name: String,
    pub type_name: String,
    /// The table column this result column comes straight from; `None` for
    /// expressions.
    pub origin: Option<ColumnOrigin>,
}

impl ColumnMeta {
    /// Whether the values are numbers, by the type name the driver gives: the
    /// same types that `mysql` and `psql` align to the right. Text that looks
    /// like a number is not one.
    pub fn is_numeric(&self) -> bool {
        matches!(
            self.type_name.as_str(),
            // MySQL and MariaDB
            "TINY" | "SHORT" | "INT24" | "LONG" | "LONGLONG" | "DECIMAL" | "NEWDECIMAL"
                | "FLOAT" | "DOUBLE" | "YEAR"
            // PostgreSQL
                | "int2" | "int4" | "int8" | "numeric" | "float4" | "float8" | "money"
                | "oid" | "xid" | "xid8" | "cid"
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ColumnOrigin {
    pub database: String,
    pub table: String,
    pub column: String,
}

/// A declared foreign key: `table.columns` refer to `ref_table.ref_columns`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub name: String,
    pub table: String,
    pub columns: Vec<String>,
    pub ref_database: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
}

/// Result of a single statement.
#[derive(Clone, Debug, Default)]
pub struct ResultSet {
    pub columns: Vec<ColumnMeta>,
    pub rows: Vec<Vec<Cell>>,
    /// `true` if there were more rows than `max_rows`.
    pub truncated: bool,
    pub affected_rows: u64,
    pub last_insert_id: Option<u64>,
    pub elapsed: Duration,
}

impl ResultSet {
    pub fn has_rows(&self) -> bool {
        !self.columns.is_empty()
    }
}

/// The first rows of a run that is not done yet, to look at while the rest
/// comes in. Shared between the run and the screen.
#[derive(Debug, Default)]
pub struct FirstRows {
    set: Mutex<Option<ResultSet>>,
    offered: AtomicBool,
}

impl FirstRows {
    /// More than fit on a screen.
    pub const COUNT: usize = 200;
    /// A server that finds a row now and then: show what is there by now.
    const LONG: Duration = Duration::from_millis(500);

    /// For every row that came in, with all rows of its result so far. `since`
    /// is when the run started.
    pub fn offer(&self, since: Instant, columns: &[ColumnMeta], rows: &[Vec<Cell>]) {
        if rows.len() > Self::COUNT {
            return;
        }
        let long = || !self.offered.load(Ordering::Relaxed) && since.elapsed() >= Self::LONG;
        if rows.len() == Self::COUNT || long() {
            self.offered.store(true, Ordering::Relaxed);
            *self.set.lock().unwrap() = Some(ResultSet {
                columns: columns.to_vec(),
                rows: rows.to_vec(),
                ..ResultSet::default()
            });
        }
    }

    /// What is new to show.
    pub fn take(&self) -> Option<ResultSet> {
        self.set.lock().unwrap().take()
    }
}

/// Properties of a table from `information_schema.TABLES`. `None` where the
/// server has no value (views have no sizes or engine).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableProps {
    pub kind: TableKind,
    pub engine: Option<String>,
    pub row_format: Option<String>,
    /// An estimate for InnoDB.
    pub rows_estimate: Option<u64>,
    pub avg_row_length: Option<u64>,
    pub data_length: Option<u64>,
    pub index_length: Option<u64>,
    pub auto_increment: Option<u64>,
    pub collation: Option<String>,
    /// `YYYY-MM-DD HH:MM:SS`.
    pub created: Option<String>,
    pub updated: Option<String>,
    pub comment: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TableKind {
    #[default]
    Table,
    View,
    SystemView,
}

#[derive(Clone, Debug)]
pub struct TableInfo {
    pub name: String,
    pub kind: TableKind,
    pub engine: Option<String>,
    pub rows_estimate: Option<u64>,
    pub comment: String,
}

#[derive(Clone, Debug)]
pub struct ColumnInfo {
    pub name: String,
    pub column_type: String,
    pub nullable: bool,
    pub key: String,
    pub default: Option<String>,
    pub extra: String,
    pub comment: String,
}

#[derive(Clone, Debug)]
pub struct IndexInfo {
    pub name: String,
    pub unique: bool,
    /// The primary key, whatever the index is called.
    pub primary: bool,
    pub columns: Vec<String>,
    pub index_type: String,
}

#[derive(Clone, Debug)]
pub struct TableStructure {
    pub columns: Vec<ColumnInfo>,
    pub indexes: Vec<IndexInfo>,
    pub ddl: String,
}

/// What the server reports about itself after connecting.
#[derive(Clone, Debug)]
pub struct ServerInfo {
    pub version: String,
    pub flavor: DriverKind,
}

impl ServerInfo {
    /// `MariaDB 11.4.5`: MariaDB puts its name in the version too
    /// (`11.4.5-MariaDB`); it is shown once.
    pub fn label(&self) -> String {
        let flavor = self.flavor.label();
        let version = match self.version.split_once(&format!("-{flavor}")) {
            Some((number, rest)) => format!("{number}{rest}"),
            None => self.version.clone(),
        };
        format!("{flavor} {version}")
    }

    /// Only the number of the version, for where room is short: `11.4.5`. All
    /// of a version that does not start with one.
    pub fn number(&self) -> &str {
        if !self.version.starts_with(|c: char| c.is_ascii_digit()) {
            return &self.version;
        }
        let rest = |c: char| !c.is_ascii_digit() && c != '.';
        self.version.split(rest).next().unwrap_or_default()
    }
}

enum SortKey<'a> {
    Null,
    Number(f64),
    Text(&'a str),
    Binary(usize),
}

impl SortKey<'_> {
    fn rank(&self) -> u8 {
        match self {
            SortKey::Null => 0,
            SortKey::Number(_) => 1,
            SortKey::Text(_) => 2,
            SortKey::Binary(_) => 3,
        }
    }

    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (SortKey::Number(a), SortKey::Number(b)) => a.total_cmp(b),
            (SortKey::Text(a), SortKey::Text(b)) => a
                .to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b)),
            (SortKey::Binary(a), SortKey::Binary(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, ColumnMeta};

    fn text(s: &str) -> Cell {
        Cell::Text(s.into())
    }

    #[test]
    fn sort_cmp_orders_nulls_numbers_and_text() {
        let mut cells = [
            text("10"),
            Cell::Null,
            text("9"),
            text("-2.5"),
            text("b"),
            text("A"),
            text("1a"),
        ];
        cells.sort_by(Cell::sort_cmp);
        let shown: Vec<String> = cells.iter().map(Cell::to_clipboard).collect();
        assert_eq!(shown, ["NULL", "-2.5", "9", "10", "1a", "A", "b"]);
    }

    #[test]
    fn only_number_types_are_numeric() {
        let numeric = |type_name: &str| {
            ColumnMeta {
                name: "n".into(),
                type_name: type_name.into(),
                origin: None,
            }
            .is_numeric()
        };
        for name in ["TINY", "LONGLONG", "NEWDECIMAL", "int4", "numeric"] {
            assert!(numeric(name), "{name}");
        }
        for name in ["VAR_STRING", "DATETIME", "BIT", "text", "int4[]", "bool"] {
            assert!(!numeric(name), "{name}");
        }
    }

    #[test]
    fn server_label_names_the_flavor_once() {
        let info = |version: &str, flavor| super::ServerInfo {
            version: version.into(),
            flavor,
        };
        assert_eq!(
            info("11.4.5-MariaDB", super::DriverKind::MariaDb).label(),
            "MariaDB 11.4.5"
        );
        assert_eq!(
            info("10.11.6-MariaDB-0+deb12u1", super::DriverKind::MariaDb).label(),
            "MariaDB 10.11.6-0+deb12u1"
        );
        assert_eq!(
            info("8.0.36", super::DriverKind::MySql).label(),
            "MySQL 8.0.36"
        );
    }

    #[test]
    fn the_number_of_a_version_leaves_out_the_rest() {
        for (version, number) in [
            ("11.4.5-MariaDB", "11.4.5"),
            ("8.0.42-0ubuntu0.22.04.1", "8.0.42"),
            ("17.2 (Debian 17.2-1)", "17.2"),
            ("8.0.42", "8.0.42"),
            ("devel 18", "devel 18"),
            ("", ""),
        ] {
            let info = super::ServerInfo {
                version: version.into(),
                flavor: super::DriverKind::MySql,
            };
            assert_eq!(info.number(), number, "{version}");
        }
    }
}
