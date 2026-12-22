//! Read-only migration of the four public connection fields from a selected trial library.
use crate::{
    connections::{self, ImportPreview},
    model::Profile,
};
use anyhow::{Context, Result, anyhow, ensure};
use rusqlite::{Connection, OpenFlags, Row, types::ValueRef};
use std::{fs, path::Path, time::Duration};

const MAX_DATABASE_BYTES: u64 = 8_000_000;
const MAX_ROWS: usize = 2_048;
const MAX_FIELD_BYTES: usize = 1_024;
const INVALID: &str = "Invalid or oversized legacy hosts.sqlite3 database";

/// Preview one explicitly chosen hosts.sqlite3 on a blocking worker. Never discover sibling
/// databases, resolve source IDs to credentials or commit the preview on the caller’s behalf.
pub fn preview(path: &Path, existing: &[Profile]) -> Result<ImportPreview> {
    // SQLite diagnostics can contain attacker-controlled schema text. Do not forward them.
    let records = read_hosts(path).map_err(|_| anyhow!(INVALID))?;
    connections::preview(std::str::from_utf8(&records)?, existing)
}

fn read_hosts(path: &Path) -> Result<Vec<u8>> {
    // Absolute picker paths also rule out file: URIs even if SQLite enables them globally.
    ensure!(path.is_absolute(), INVALID);
    let name = path
        .file_name()
        .filter(|name| name.eq_ignore_ascii_case("hosts.sqlite3"))
        .context(INVALID)?;
    // Resolve platform aliases such as macOS /var, never the selected leaf symlink.
    let path = path.parent().context(INVALID)?.canonicalize()?.join(name);
    let metadata = fs::symlink_metadata(&path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_DATABASE_BYTES,
        INVALID
    );
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_secs(1))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")?;
    // Keep the schema checks and the projection on the same read snapshot.
    let tx = db.transaction()?;
    validate_schema(&tx)?;
    let mut statement = tx.prepare(
        "SELECT CASE WHEN octet_length(name) <= ?1 THEN name END,
                CASE WHEN octet_length(host) <= ?1 THEN host END,
                CASE WHEN typeof(port) = 'integer' THEN port END,
                CASE WHEN octet_length(username) <= ?1 THEN username END
         FROM main.hosts NOT INDEXED ORDER BY rowid LIMIT ?2",
    )?;
    let mut rows = statement.query([MAX_FIELD_BYTES as i64, MAX_ROWS as i64 + 1])?;

    // Use the real CSV preview rules without a temporary file. The writer quotes untrusted
    // fields; the fifth cell is always empty. Only the CSV importer assigns fresh UUIDs,
    // validates endpoints and marks duplicates against the snapshot and earlier valid rows.
    let mut records = csv::Writer::from_writer(Vec::new());
    records.write_record(["name", "host", "port", "username", "password"])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += 1;
        ensure!(count <= MAX_ROWS, INVALID);
        let port = row.get::<_, u16>(2).unwrap_or_default().to_string();
        records.write_record([text(row, 0)?, text(row, 1)?, &port, text(row, 3)?, ""])?;
    }
    Ok(records.into_inner()?)
}

/// Reject views, virtual tables and computed columns before selecting any host data.
fn validate_schema(db: &Connection) -> Result<()> {
    const COLUMNS: [(&str, &str); 8] = [
        ("id", "TEXT"),
        ("name", "TEXT"),
        ("host", "TEXT"),
        ("port", "INTEGER"),
        ("username", "TEXT"),
        ("group_name", "TEXT"),
        ("favorite", "INTEGER"),
        ("last", "INTEGER"),
    ];
    db.query_row(
        "SELECT 1 FROM main.sqlite_schema WHERE name='hosts' AND type='table' AND rootpage>0",
        [],
        |_| Ok(()),
    )?;
    let ordinary = db.query_row("PRAGMA main.table_list('hosts')", [], |row| {
        Ok(row.get::<_, String>(2)? == "table"
            && row.get::<_, i64>(3)? == COLUMNS.len() as i64
            && row.get::<_, i64>(4)? == 0)
    })?;
    ensure!(ordinary, INVALID);
    let mut statement = db.prepare("PRAGMA main.table_xinfo('hosts')")?;
    let mut columns = statement.query([])?;
    for (name, ty) in COLUMNS {
        let row = columns.next()?.context(INVALID)?;
        ensure!(
            row.get::<_, String>(1)? == name
                && row.get::<_, String>(2)?.eq_ignore_ascii_case(ty)
                && row.get::<_, i64>(5)? == i64::from(name == "id")
                && row.get::<_, i64>(6)? == 0,
            INVALID
        );
    }
    Ok(())
}

/// Invalid text becomes an empty required field: retain the row as an error, never truncate it.
fn text<'a>(row: &'a Row<'_>, column: usize) -> rusqlite::Result<&'a str> {
    Ok(match row.get_ref(column)? {
        ValueRef::Text(bytes) if bytes.len() <= MAX_FIELD_BYTES => std::str::from_utf8(bytes)
            .ok()
            .filter(|s| !s.trim().chars().any(char::is_control))
            .unwrap_or_default(),
        _ => "",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Id;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const SCHEMA: &str = "CREATE TABLE hosts(
        id TEXT PRIMARY KEY, name TEXT, host TEXT, port INTEGER, username TEXT,
        group_name TEXT, favorite INTEGER, last INTEGER)";

    fn fixture(schema: &str) -> (TempDir, PathBuf, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hosts.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(schema).unwrap();
        (dir, path, db)
    }

    #[test]
    fn source_ids_cannot_replace_local_profiles_or_supply_passwords() {
        let (_dir, path, db) = fixture(SCHEMA);
        let local = Profile {
            id: Id::new_v4(),
            name: "Local".into(),
            host: "example.test".into(),
            port: 22,
            username: "alice".into(),
        };
        db.execute(
            "INSERT INTO hosts VALUES (?1, ?2, 'example.test', 22, ' alice ', 'unused', 1, 10)",
            [local.id.to_string(), "Alias, \"desktop\"".into()],
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO hosts(id,name,host,port,username) VALUES
             ('b', ' Local ', 'EXAMPLE.test', 22, 'alice'),
             ('c', 'Alias, \"desktop\"', 'EXAMPLE.test', 22, 'alice'),
             ('d', 'Local', 'example.test', 2222, 'alice,not-a-password')",
        )
        .unwrap();
        drop(db);
        let original = fs::read(&path).unwrap();
        let existing = std::slice::from_ref(&local);
        let result = preview(&path, existing).unwrap();
        assert_eq!(fs::read(path).unwrap(), original);
        assert_eq!(result.rows.len(), 4);
        assert!(
            result
                .rows
                .iter()
                .all(|r| r.password.is_none() && r.error.is_none())
        );
        let first = result.rows[0].profile.as_ref().unwrap();
        assert_ne!(first.id, local.id);
        assert_eq!(first.username, "alice");
        assert_eq!(result.rows[0].duplicate, None);
        assert_eq!(result.rows[1].duplicate, Some(local.id));
        assert_eq!(result.rows[2].duplicate, Some(first.id));
        assert_eq!(result.rows[3].duplicate, None);
        for replace in [false, true] {
            let merged = connections::merge(existing, &result, replace);
            assert_eq!(merged.len(), 3);
            assert_eq!(merged[0].id, local.id);
            assert_eq!(merged[1].id, first.id);
            assert_eq!(merged[2].username, "alice,not-a-password");
        }
    }

    #[test]
    fn bad_fields_remain_numbered_errors_without_truncation_or_coercion() {
        let (_dir, path, db) = fixture(SCHEMA);
        db.execute(
            "INSERT INTO hosts(id,name,host,port,username) VALUES
             ('a', 'a', 'h', 0, 'u'), ('b', 'b', 'h', 65536, 'u'),
             ('c', 'c', 'h', 22.5, 'u'), ('d', 'd', 'bad host', 22, 'u'),
             ('e', 'e', 'h', 22, NULL), ('f', 'f', 'h', 22, CAST(x'FF' AS TEXT)),
             ('g', 'g', 'h', 22, x'41'), ('h', ?1, 'h', 22, 'u'),
             ('i', ?2, 'h', 65535, 'u')",
            ["x".repeat(MAX_FIELD_BYTES + 1), "x".repeat(MAX_FIELD_BYTES)],
        )
        .unwrap();
        let result = preview(&path, &[]).unwrap();
        assert_eq!(result.rows.len(), 9);
        for (index, row) in result.rows.iter().enumerate() {
            assert_eq!(row.row, index + 1);
            assert!(row.password.is_none());
            assert_eq!(row.error.is_some(), index < 8);
            assert_eq!(row.profile.is_some(), index == 8);
        }
        assert_eq!(
            result.rows[8].profile.as_ref().unwrap().name.len(),
            MAX_FIELD_BYTES
        );
    }

    #[test]
    fn rejects_views_computed_columns_and_incompatible_tables() {
        for schema in [
            "CREATE VIEW hosts AS SELECT 'i' AS id, 'n' AS name, 'h' AS host, 22 AS port,
             'u' AS username, '' AS group_name, 0 AS favorite, 0 AS last",
            "CREATE TABLE hosts(id TEXT PRIMARY KEY, name TEXT AS (group_name), host TEXT,
             port INTEGER, username TEXT, group_name TEXT, favorite INTEGER, last INTEGER)",
            "CREATE TABLE hosts(id TEXT, name TEXT, host TEXT, port INTEGER, username TEXT,
             group_name TEXT, favorite INTEGER, last INTEGER)",
            "CREATE TABLE hosts(id TEXT PRIMARY KEY, name TEXT, host TEXT, port INTEGER,
             username TEXT, group_name TEXT, favorite INTEGER, last INTEGER, extra TEXT)",
        ] {
            let (_dir, path, _db) = fixture(schema);
            assert_eq!(preview(&path, &[]).unwrap_err().to_string(), INVALID);
        }
    }

    #[test]
    fn excess_rows_abort_the_whole_preview() {
        let (_dir, path, db) = fixture(SCHEMA);
        db.execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < ?1)
             INSERT INTO hosts(id,name,host,port,username) SELECT i,'n','h',22,'u' FROM n",
            [MAX_ROWS as i64],
        )
        .unwrap();
        assert_eq!(preview(&path, &[]).unwrap().rows.len(), MAX_ROWS);
        db.execute("INSERT INTO hosts(id) VALUES ('extra')", [])
            .unwrap();
        assert!(preview(&path, &[]).is_err());
    }

    #[test]
    fn only_a_selected_regular_file_is_eligible() {
        let (dir, path, db) = fixture(SCHEMA);
        drop(db);
        let uri = format!("file:{}?mode=ro", path.display());
        assert!(preview(Path::new(&uri), &[]).is_err());
        let other = dir.path().join("other.sqlite3");
        fs::copy(&path, &other).unwrap();
        assert!(preview(&other, &[]).is_err());
        let nested = dir.path().join("child");
        fs::create_dir(&nested).unwrap();
        let selected = nested.join("hosts.sqlite3");
        assert!(preview(&selected, &[]).is_err());
        assert!(!selected.exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(path, &selected).unwrap();
            assert!(preview(&selected, &[]).is_err());
        }
    }
}
