use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::sql::{build_pk_where, escape_literal, quote_ident};
use crate::types::*;

type SqliteConn = Arc<Mutex<rusqlite::Connection>>;

fn with_conn<T, F>(conn: &SqliteConn, f: F) -> Result<T, String>
where
    F: FnOnce(&rusqlite::Connection) -> Result<T, rusqlite::Error>,
{
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    f(&c).map_err(|e| format!("SQLite error: {}", e))
}

pub(super) fn test_connection(path: &str) -> Result<String, String> {
    let start = Instant::now();
    let conn = rusqlite::Connection::open(path).map_err(|e| format!("Connection failed: {}", e))?;
    let version: String = conn
        .query_row("SELECT sqlite_version()", [], |r| r.get(0))
        .map_err(|e| format!("Query failed: {}", e))?;
    let elapsed = start.elapsed().as_millis();
    Ok(format!("SQLite {} ({}ms)", version, elapsed))
}

pub(super) fn get_databases(_conn: &SqliteConn) -> Result<Vec<String>, String> {
    Ok(vec!["main".to_string()])
}

pub(super) fn get_schemas(_conn: &SqliteConn) -> Result<Vec<SchemaInfo>, String> {
    Ok(vec![SchemaInfo {
        name: "main".to_string(),
        is_system: false,
    }])
}

pub(super) fn get_tables(conn: &SqliteConn, _schema: &str) -> Result<Vec<TableInfo>, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(
            "SELECT name, type FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY type, name",
        )?;
        let rows = stmt.query_map([], |row| {
            let name: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let table_type = if kind == "view" { "VIEW" } else { "BASE TABLE" };
            Ok(TableInfo {
                schema: "main".to_string(),
                name,
                table_type: table_type.to_string(),
                row_count_estimate: None,
                parent_table: None,
            })
        })?;
        let mut tables: Vec<TableInfo> = rows.filter_map(|r| r.ok()).collect();
        for t in &mut tables {
            if t.table_type == "BASE TABLE" {
                if let Ok(count) = c.query_row(
                    &format!("SELECT COUNT(*) FROM {}", quote_ident(&t.name)),
                    [],
                    |r| r.get::<_, i64>(0),
                ) {
                    t.row_count_estimate = Some(count);
                }
            }
        }
        Ok(tables)
    })
}

pub(super) fn get_columns(
    conn: &SqliteConn,
    _schema: &str,
    table: &str,
) -> Result<Vec<ColumnDetail>, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(&format!("PRAGMA table_info({})", quote_ident(table)))?;
        let rows = stmt.query_map([], |row| {
            let cid: i32 = row.get(0)?;
            let name: String = row.get(1)?;
            let type_name: String = row.get(2)?;
            let notnull: bool = row.get(3)?;
            let dflt_value: Option<String> = row.get(4)?;
            let pk: i32 = row.get(5)?;
            Ok(ColumnDetail {
                name,
                type_name,
                nullable: !notnull,
                default_value: dflt_value,
                is_primary_key: pk > 0,
                max_length: None,
                ordinal_position: cid + 1,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
    })
}

pub(super) fn get_indexes(
    conn: &SqliteConn,
    _schema: &str,
    table: &str,
) -> Result<Vec<IndexInfo>, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(&format!("PRAGMA index_list({})", quote_ident(table)))?;
        let index_list: Vec<(String, bool, String)> = stmt
            .query_map([], |row| {
                let name: String = row.get(1)?;
                let unique: bool = row.get(2)?;
                let origin: String = row.get(3)?;
                Ok((name, unique, origin))
            })?
            .filter_map(|r| r.ok())
            .collect();

        let mut indexes = Vec::new();
        for (idx_name, unique, origin) in &index_list {
            let mut col_stmt =
                c.prepare(&format!("PRAGMA index_info({})", quote_ident(idx_name)))?;
            let cols: Vec<String> = col_stmt
                .query_map([], |row| row.get::<_, String>(2))?
                .filter_map(|r| r.ok())
                .collect();

            let definition = c
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type='index' AND name=?1",
                    [idx_name],
                    |r| r.get::<_, Option<String>>(0),
                )
                .unwrap_or(None)
                .unwrap_or_default();

            indexes.push(IndexInfo {
                name: idx_name.clone(),
                columns: cols.join(", "),
                is_unique: *unique,
                is_primary: origin == "pk",
                index_type: "btree".to_string(),
                definition,
            });
        }
        Ok(indexes)
    })
}

pub(super) fn get_constraints(
    conn: &SqliteConn,
    _schema: &str,
    table: &str,
) -> Result<Vec<ConstraintInfo>, String> {
    with_conn(conn, |c| {
        let mut constraints = Vec::new();

        // Primary key
        let mut stmt = c.prepare(&format!("PRAGMA table_info({})", quote_ident(table)))?;
        let pk_cols: Vec<String> = stmt
            .query_map([], |row| {
                let pk: i32 = row.get(5)?;
                let name: String = row.get(1)?;
                Ok((name, pk))
            })?
            .filter_map(|r| r.ok())
            .filter(|(_, pk)| *pk > 0)
            .map(|(n, _)| n)
            .collect();

        if !pk_cols.is_empty() {
            constraints.push(ConstraintInfo {
                name: format!("{}_pkey", table),
                constraint_type: "PRIMARY KEY".to_string(),
                columns: pk_cols.join(", "),
                foreign_table: None,
                foreign_columns: None,
                definition: None,
            });
        }

        // Foreign keys
        let mut fk_stmt = c.prepare(&format!("PRAGMA foreign_key_list({})", quote_ident(table)))?;
        let fks: Vec<(i32, String, String, String)> = fk_stmt
            .query_map([], |row| {
                let id: i32 = row.get(0)?;
                let ref_table: String = row.get(2)?;
                let from: String = row.get(3)?;
                let to: String = row.get(4)?;
                Ok((id, ref_table, from, to))
            })?
            .filter_map(|r| r.ok())
            .collect();

        let mut fk_groups: std::collections::HashMap<i32, (String, Vec<String>, Vec<String>)> =
            std::collections::HashMap::new();
        for (id, ref_table, from, to) in fks {
            let entry = fk_groups
                .entry(id)
                .or_insert_with(|| (ref_table, Vec::new(), Vec::new()));
            entry.1.push(from);
            entry.2.push(to);
        }

        for (id, (ref_table, from_cols, to_cols)) in &fk_groups {
            constraints.push(ConstraintInfo {
                name: format!("{}_fk_{}", table, id),
                constraint_type: "FOREIGN KEY".to_string(),
                columns: from_cols.join(", "),
                foreign_table: Some(ref_table.clone()),
                foreign_columns: Some(to_cols.join(", ")),
                definition: None,
            });
        }

        Ok(constraints)
    })
}

pub(super) fn get_functions(
    _conn: &SqliteConn,
    _schema: &str,
) -> Result<Vec<FunctionInfo>, String> {
    Ok(vec![])
}

pub(super) fn get_foreign_keys(
    conn: &SqliteConn,
    _schema: &str,
    table: &str,
) -> Result<Vec<ForeignKeyDetail>, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(&format!("PRAGMA foreign_key_list({})", quote_ident(table)))?;
        let rows = stmt.query_map([], |row| {
            let id: i32 = row.get(0)?;
            let ref_table: String = row.get(2)?;
            let from: String = row.get(3)?;
            let to: String = row.get(4)?;
            Ok(ForeignKeyDetail {
                column_name: from,
                foreign_schema: "main".to_string(),
                foreign_table: ref_table,
                foreign_column: to,
                constraint_name: format!("fk_{}", id),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()
    })
}

pub(super) fn get_row_count(conn: &SqliteConn, _schema: &str, table: &str) -> Result<i64, String> {
    with_conn(conn, |c| {
        let sql = format!("SELECT COUNT(*) FROM {}", quote_ident(table));
        c.query_row(&sql, [], |r| r.get(0))
    })
}

fn extract_sqlite_row(row: &rusqlite::Row, col_count: usize) -> Vec<Option<String>> {
    (0..col_count)
        .map(|i| {
            use rusqlite::types::ValueRef;
            match row.get_ref(i) {
                Ok(ValueRef::Null) => None,
                Ok(ValueRef::Integer(v)) => Some(v.to_string()),
                Ok(ValueRef::Real(v)) => Some(v.to_string()),
                Ok(ValueRef::Text(v)) => Some(String::from_utf8_lossy(v).to_string()),
                Ok(ValueRef::Blob(v)) => Some(format!(
                    "x'{}'",
                    v.iter().map(|b| format!("{:02x}", b)).collect::<String>()
                )),
                Err(_) => Some("(error)".to_string()),
            }
        })
        .collect()
}

pub(super) fn execute_query(conn: &SqliteConn, sql: &str) -> Result<QueryResult, String> {
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let start = Instant::now();
    let trimmed = sql.trim().to_uppercase();
    let is_mutation = trimmed.starts_with("INSERT")
        || trimmed.starts_with("UPDATE")
        || trimmed.starts_with("DELETE")
        || trimmed.starts_with("DROP")
        || trimmed.starts_with("ALTER")
        || trimmed.starts_with("CREATE")
        || trimmed.starts_with("TRUNCATE");

    if is_mutation && !trimmed.contains("RETURNING") {
        c.execute_batch(sql)
            .map_err(|e| format!("SQLite error: {}", e))?;
        let affected = c.changes() as u64;
        let elapsed = start.elapsed().as_millis();
        return Ok(QueryResult {
            columns: vec![],
            rows: vec![],
            row_count: 0,
            execution_time_ms: elapsed,
            is_mutation: true,
            affected_rows: Some(affected),
        });
    }

    let mut stmt = c.prepare(sql).map_err(|e| format!("SQLite error: {}", e))?;
    let col_count = stmt.column_count();
    let col_names: Vec<String> = (0..col_count)
        .map(|i| stmt.column_name(i).unwrap_or("?").to_string())
        .collect();
    let columns: Vec<ColumnInfo> = col_names
        .iter()
        .map(|name| ColumnInfo {
            name: name.clone(),
            type_name: "TEXT".to_string(),
        })
        .collect();

    let mut result_rows = Vec::new();
    let mut rows = stmt.query([]).map_err(|e| format!("SQLite error: {}", e))?;
    while let Some(row) = rows.next().map_err(|e| format!("SQLite error: {}", e))? {
        result_rows.push(extract_sqlite_row(row, col_count));
    }

    let elapsed = start.elapsed().as_millis();
    let count = result_rows.len();
    Ok(QueryResult {
        columns,
        rows: result_rows,
        row_count: count,
        execution_time_ms: elapsed,
        is_mutation,
        affected_rows: if is_mutation { Some(0) } else { None },
    })
}

pub(super) fn get_table_data(
    conn: &SqliteConn,
    request: &TableDataRequest,
) -> Result<QueryResult, String> {
    let order_clause = match (&request.sort_column, &request.sort_direction) {
        (Some(col), Some(dir)) => format!("ORDER BY {} {}", quote_ident(col), dir),
        _ => String::new(),
    };

    let where_clause = match &request.filter {
        Some(f) if !f.is_empty() => format!("WHERE {}", f),
        _ => String::new(),
    };

    let sql = format!(
        "SELECT * FROM {} {} {} LIMIT {} OFFSET {}",
        quote_ident(&request.table),
        where_clause,
        order_clause,
        request.limit,
        request.offset,
    );

    execute_query(conn, &sql).map(|mut r| {
        r.is_mutation = false;
        r.affected_rows = None;
        r
    })
}

pub(super) fn update_cell(conn: &SqliteConn, request: &UpdateCellRequest) -> Result<(), String> {
    if request.pk_columns.is_empty() {
        return Err("Cannot update: table has no primary key".to_string());
    }
    let set_clause = match &request.value {
        Some(v) => format!("{} = {}", quote_ident(&request.column), escape_literal(v)),
        None => format!("{} = NULL", quote_ident(&request.column)),
    };
    let where_clause = build_pk_where(DbKind::Sqlite, &request.pk_columns, &request.pk_values)?;
    let sql = format!(
        "UPDATE {} SET {} WHERE {}",
        quote_ident(&request.table),
        set_clause,
        where_clause
    );

    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let affected = c
        .execute(&sql, [])
        .map_err(|e| format!("SQLite error: {}", e))?;
    if affected == 0 {
        return Err("No rows matched — the row may have been modified or deleted".to_string());
    }
    Ok(())
}

pub(super) fn insert_row(conn: &SqliteConn, request: &InsertRowRequest) -> Result<(), String> {
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;

    if request.columns.is_empty() {
        let sql = format!("INSERT INTO {} DEFAULT VALUES", quote_ident(&request.table));
        c.execute(&sql, [])
            .map_err(|e| format!("SQLite error: {}", e))?;
        return Ok(());
    }

    let cols: Vec<String> = request.columns.iter().map(|c| quote_ident(c)).collect();
    let vals: Vec<String> = request
        .values
        .iter()
        .map(|v| match v {
            Some(val) => escape_literal(val),
            None => "NULL".to_string(),
        })
        .collect();

    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        quote_ident(&request.table),
        cols.join(", "),
        vals.join(", "),
    );
    c.execute(&sql, [])
        .map_err(|e| format!("SQLite error: {}", e))?;
    Ok(())
}

pub(super) fn delete_row(conn: &SqliteConn, request: &DeleteRowRequest) -> Result<u64, String> {
    if request.pk_columns.is_empty() {
        return Err("Cannot delete: table has no primary key".to_string());
    }
    let where_clause = build_pk_where(DbKind::Sqlite, &request.pk_columns, &request.pk_values)?;
    let sql = format!(
        "DELETE FROM {} WHERE {}",
        quote_ident(&request.table),
        where_clause
    );

    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let affected = c
        .execute(&sql, [])
        .map_err(|e| format!("SQLite error: {}", e))?;
    Ok(affected as u64)
}

pub(super) fn apply_changes(
    conn: &SqliteConn,
    request: &ApplyChangesRequest,
) -> Result<ApplyChangesResult, String> {
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let tbl = quote_ident(&request.table);

    c.execute_batch("BEGIN")
        .map_err(|e| format!("SQLite error: {}", e))?;

    let rollback = |c: &rusqlite::Connection, msg: String| -> Result<ApplyChangesResult, String> {
        c.execute_batch("ROLLBACK").ok();
        Err(msg)
    };

    let mut total_deleted: u64 = 0;
    for del in &request.deletes {
        let where_clause = match build_pk_where(DbKind::Sqlite, &request.pk_columns, &del.pk_values)
        {
            Ok(w) => w,
            Err(e) => return rollback(&c, e),
        };
        let sql = format!("DELETE FROM {} WHERE {}", tbl, where_clause);
        match c.execute(&sql, []) {
            Ok(n) => total_deleted += n as u64,
            Err(e) => return rollback(&c, format!("Delete failed: {}", e)),
        }
    }

    let mut total_updated: u64 = 0;
    for edit in &request.edits {
        let where_clause =
            match build_pk_where(DbKind::Sqlite, &request.pk_columns, &edit.pk_values) {
                Ok(w) => w,
                Err(e) => return rollback(&c, e),
            };
        let set_parts: Vec<String> = edit
            .changes
            .iter()
            .map(|(col, val)| match val {
                Some(v) => format!("{} = {}", quote_ident(col), escape_literal(v)),
                None => format!("{} = NULL", quote_ident(col)),
            })
            .collect();
        if set_parts.is_empty() {
            continue;
        }
        let sql = format!(
            "UPDATE {} SET {} WHERE {}",
            tbl,
            set_parts.join(", "),
            where_clause
        );
        match c.execute(&sql, []) {
            Ok(n) => total_updated += n as u64,
            Err(e) => return rollback(&c, format!("Update failed: {}", e)),
        }
    }

    let mut total_inserted: u64 = 0;
    for ins in &request.inserts {
        if ins.columns.is_empty() {
            let sql = format!("INSERT INTO {} DEFAULT VALUES", tbl);
            match c.execute(&sql, []) {
                Ok(n) => total_inserted += n as u64,
                Err(e) => return rollback(&c, format!("Insert failed: {}", e)),
            }
        } else {
            let cols: Vec<String> = ins.columns.iter().map(|c| quote_ident(c)).collect();
            let vals: Vec<String> = ins
                .values
                .iter()
                .map(|v| match v {
                    Some(val) => escape_literal(val),
                    None => "NULL".to_string(),
                })
                .collect();
            let sql = format!(
                "INSERT INTO {} ({}) VALUES ({})",
                tbl,
                cols.join(", "),
                vals.join(", ")
            );
            match c.execute(&sql, []) {
                Ok(n) => total_inserted += n as u64,
                Err(e) => return rollback(&c, format!("Insert failed: {}", e)),
            }
        }
    }

    c.execute_batch("COMMIT")
        .map_err(|e| format!("SQLite error: {}", e))?;

    Ok(ApplyChangesResult {
        deleted: total_deleted,
        updated: total_updated,
        inserted: total_inserted,
    })
}

pub(super) fn get_completion_schema(
    conn: &SqliteConn,
    _schema: &str,
) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    with_conn(conn, |c| {
        let mut tables_stmt = c.prepare(
            "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%'"
        )?;
        let table_names: Vec<String> = tables_stmt
            .query_map([], |r| r.get(0))?
            .filter_map(|r| r.ok())
            .collect();

        let mut map = std::collections::HashMap::new();
        for table in table_names {
            let mut col_stmt = c.prepare(&format!("PRAGMA table_info({})", quote_ident(&table)))?;
            let cols: Vec<String> = col_stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .filter_map(|r| r.ok())
                .collect();
            map.insert(table, cols);
        }
        Ok(map)
    })
}

pub(super) fn get_table_listing(conn: &SqliteConn, _schema: &str) -> Result<String, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(
            "SELECT name, type FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY name",
        )?;
        let entries: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(|r| r.ok())
            .collect();

        let mut listing = String::new();
        for (name, kind) in &entries {
            let kind_str = if kind == "view" { " [view]" } else { "" };
            let row_count: i64 = if kind != "view" {
                c.query_row(
                    &format!("SELECT COUNT(*) FROM {}", quote_ident(name)),
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0)
            } else {
                0
            };
            listing.push_str(&format!("{}{} (~{} rows)\n", name, kind_str, row_count));
        }
        Ok(listing)
    })
}

pub(super) fn get_schema_context(conn: &SqliteConn) -> Result<String, String> {
    with_conn(conn, |c| {
        let mut stmt = c.prepare(
            "SELECT name, type, sql FROM sqlite_master \
             WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY name",
        )?;

        let entries: Vec<(String, String, Option<String>)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .filter_map(|r| r.ok())
            .collect();

        let mut context = String::from("TABLES (SQLite database):\n\n");
        for (name, kind, ddl) in &entries {
            let kind_str = if kind == "view" { " [view]" } else { "" };

            let row_count: i64 = if kind != "view" {
                c.query_row(
                    &format!("SELECT COUNT(*) FROM {}", quote_ident(name)),
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0)
            } else {
                0
            };

            context.push_str(&format!("{}{} (~{} rows)\n", name, kind_str, row_count));

            if let Some(sql) = ddl {
                context.push_str(&format!("  DDL: {}\n", sql));
            }

            let mut col_stmt = c.prepare(&format!("PRAGMA table_info({})", quote_ident(name)))?;
            let cols: Vec<(String, String, bool, i32)> = col_stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, bool>(3)?,
                        r.get::<_, i32>(5)?,
                    ))
                })?
                .filter_map(|r| r.ok())
                .collect();

            let col_strs: Vec<String> = cols
                .iter()
                .map(|(n, t, notnull, pk)| {
                    let mut s = format!("{} {}", n, t);
                    if *pk > 0 {
                        s.push_str(" PK");
                    }
                    if *notnull {
                        s.push_str(" NOT NULL");
                    }
                    s
                })
                .collect();
            context.push_str(&format!("  {}\n\n", col_strs.join(", ")));
        }
        Ok(context)
    })
}

pub(super) fn get_focused_schema_context(
    conn: &SqliteConn,
    _schema: &str,
    table: &str,
) -> Result<String, String> {
    with_conn(conn, |c| {
        let mut context = String::new();

        // Get the DDL for the target table
        let ddl: Option<String> = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type IN ('table', 'view') AND name = ?1",
                [table],
                |r| r.get(0),
            )
            .ok();

        if let Some(sql) = &ddl {
            context.push_str(&format!("TABLE {} <- CURRENT TABLE\n{}\n\n", table, sql));
        }

        // Get FK-related tables
        let mut fk_stmt = c.prepare(&format!("PRAGMA foreign_key_list({})", quote_ident(table)))?;
        let ref_tables: Vec<String> = fk_stmt
            .query_map([], |r| r.get::<_, String>(2))?
            .filter_map(|r| r.ok())
            .collect();

        for ref_table in &ref_tables {
            let ref_ddl: Option<String> = c
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type IN ('table', 'view') AND name = ?1",
                    [ref_table.as_str()],
                    |r| r.get(0),
                )
                .ok();
            if let Some(sql) = ref_ddl {
                context.push_str(&format!("TABLE {} (referenced)\n{}\n\n", ref_table, sql));
            }
        }

        Ok(context)
    })
}

pub(super) fn query_readonly(
    conn: &SqliteConn,
    sql: &str,
    max_rows: usize,
) -> Result<(Vec<String>, Vec<Vec<Option<String>>>), String> {
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let mut stmt = c.prepare(sql).map_err(|e| format!("SQLite error: {}", e))?;
    if !stmt.readonly() || stmt.column_count() == 0 {
        return Err("Only read-only queries are allowed here".to_string());
    }
    let col_count = stmt.column_count();
    let columns = (0..col_count)
        .map(|i| stmt.column_name(i).unwrap_or("?").to_string())
        .collect();
    let mut out = Vec::new();
    let mut rows = stmt.query([]).map_err(|e| format!("SQLite error: {}", e))?;
    while out.len() < max_rows {
        let Some(row) = rows.next().map_err(|e| format!("SQLite error: {}", e))? else {
            break;
        };
        out.push(extract_sqlite_row(row, col_count));
    }
    Ok((columns, out))
}

pub(super) fn export_rows(
    conn: &SqliteConn,
    sql: &str,
) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let mut stmt = c.prepare(sql).map_err(|e| format!("SQLite error: {}", e))?;
    let col_count = stmt.column_count();
    let columns: Vec<String> = (0..col_count)
        .map(|i| stmt.column_name(i).unwrap_or("?").to_string())
        .collect();

    let mut all_rows = Vec::new();
    let mut rows = stmt.query([]).map_err(|e| format!("SQLite error: {}", e))?;
    while let Some(row) = rows.next().map_err(|e| format!("SQLite error: {}", e))? {
        let vals: Vec<String> = extract_sqlite_row(row, col_count)
            .into_iter()
            .map(|v| v.unwrap_or_default())
            .collect();
        all_rows.push(vals);
    }
    if all_rows.is_empty() {
        return Err("Query returned no rows to export".to_string());
    }
    Ok((columns, all_rows))
}

pub(super) fn execute_multi(conn: &SqliteConn, sql: &str) -> Result<Vec<QueryResult>, String> {
    use rusqlite::fallible_iterator::FallibleIterator;
    let c = conn
        .lock()
        .map_err(|e| format!("SQLite lock error: {}", e))?;
    let err = |e: rusqlite::Error| format!("SQLite error: {}", e);
    let mut batch = rusqlite::Batch::new(&c, sql);
    let mut results = Vec::new();
    while let Some(mut stmt) = batch.next().map_err(err)? {
        let start = Instant::now();
        let col_count = stmt.column_count();
        if col_count == 0 {
            let affected = stmt.execute([]).map_err(err)? as u64;
            results.push(QueryResult {
                columns: vec![],
                rows: vec![],
                row_count: 0,
                execution_time_ms: start.elapsed().as_millis(),
                is_mutation: true,
                affected_rows: Some(affected),
            });
            continue;
        }
        let columns: Vec<ColumnInfo> = (0..col_count)
            .map(|i| ColumnInfo {
                name: stmt.column_name(i).unwrap_or("?").to_string(),
                type_name: "TEXT".to_string(),
            })
            .collect();
        let mut rows = Vec::new();
        let mut q = stmt.query([]).map_err(err)?;
        while let Some(row) = q.next().map_err(err)? {
            rows.push(extract_sqlite_row(row, col_count));
        }
        results.push(QueryResult {
            columns,
            row_count: rows.len(),
            rows,
            execution_time_ms: start.elapsed().as_millis(),
            is_mutation: false,
            affected_rows: None,
        });
    }
    Ok(results)
}

pub(super) fn get_triggers(conn: &SqliteConn) -> Result<Vec<TriggerInfo>, String> {
    let db = conn.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT name, tbl_name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(TriggerInfo {
                name: row.get(0)?,
                table_name: row.get(1)?,
                event: "".to_string(),
                timing: "".to_string(),
                definition: row.get::<_, String>(2).unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

pub(super) fn explain(conn: &SqliteConn, sql: &str) -> Result<ExplainResult, String> {
    let db = conn.lock().map_err(|e| e.to_string())?;
    let explain_sql = format!("EXPLAIN QUERY PLAN {}", sql);
    let mut stmt = db.prepare(&explain_sql).map_err(|e| e.to_string())?;
    let mut plan_text = String::new();
    let rows = stmt
        .query_map([], |row| {
            let detail: String = row.get(3)?;
            Ok(detail)
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let line = row.map_err(|e| e.to_string())?;
        plan_text.push_str(&line);
        plan_text.push('\n');
    }
    Ok(ExplainResult {
        plan_json: plan_text,
        execution_time_ms: 0.0,
        planning_time_ms: 0.0,
        total_cost: 0.0,
        node_type: "SQLite Plan".to_string(),
    })
}

pub(super) fn import_rows(
    conn: &SqliteConn,
    table: &str,
    columns: &[String],
    data_rows: &[Vec<String>],
) -> Result<ImportResult, String> {
    let mut imported: u64 = 0;
    let mut skipped: u64 = 0;
    let mut errors: Vec<String> = Vec::new();
    let db = conn.lock().map_err(|e| e.to_string())?;
    let placeholders = columns.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
    let col_list = columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let table_ref = quote_ident(table);
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        table_ref, col_list, placeholders
    );

    for (i, row) in data_rows.iter().enumerate() {
        let params: Vec<&dyn rusqlite::types::ToSql> = row
            .iter()
            .map(|v| {
                if v == "NULL" {
                    &rusqlite::types::Null as &dyn rusqlite::types::ToSql
                } else {
                    v as &dyn rusqlite::types::ToSql
                }
            })
            .collect();
        match db.execute(&sql, params.as_slice()) {
            Ok(_) => imported += 1,
            Err(e) => {
                skipped += 1;
                if errors.len() < 10 {
                    errors.push(format!("Row {}: {}", i + 1, e));
                }
            }
        }
    }
    Ok(ImportResult {
        rows_imported: imported,
        rows_skipped: skipped,
        errors,
    })
}

pub(super) fn get_schema_foreign_keys(
    conn: &SqliteConn,
    schema: &str,
) -> Result<std::collections::HashMap<String, Vec<ForeignKeyDetail>>, String> {
    let mut map = std::collections::HashMap::new();
    for t in get_tables(conn, schema)? {
        if t.table_type != "BASE TABLE" {
            continue;
        }
        let fks = get_foreign_keys(conn, schema, &t.name)?;
        if !fks.is_empty() {
            map.insert(t.name, fks);
        }
    }
    Ok(map)
}

pub(super) fn run_sql_text(conn: &SqliteConn, sql: &str) -> String {
    match execute_query(conn, sql) {
        Ok(r) => format!(
            "Query executed in {}ms. {} rows returned.",
            r.execution_time_ms, r.row_count
        ),
        Err(e) => format!("Query error: {}", e),
    }
}

pub(super) fn list_tables_text(conn: &SqliteConn) -> Result<String, String> {
    let tables = get_tables(conn, "main")?;
    let mut out = String::from("Tables:\n");
    for t in &tables {
        out.push_str(&format!(
            "  {} ({}, ~{} rows)\n",
            t.name,
            if t.table_type == "VIEW" {
                "view"
            } else {
                "table"
            },
            t.row_count_estimate.unwrap_or(0)
        ));
    }
    if tables.is_empty() {
        out.push_str("  (none)\n");
    }
    Ok(out)
}

pub(super) fn table_overview(conn: &SqliteConn) -> Result<String, String> {
    let tables = get_tables(conn, "main")?;
    let mut listing = String::new();
    for t in &tables {
        listing.push_str(&format!(
            "  {} ({}, ~{} rows)\n",
            t.name,
            if t.table_type == "VIEW" {
                "view"
            } else {
                "table"
            },
            t.row_count_estimate.unwrap_or(0)
        ));
    }
    Ok(if listing.is_empty() {
        "(no tables found)".to_string()
    } else {
        listing
    })
}

pub(super) fn readonly_query_text(conn: &SqliteConn, sql: &str) -> String {
    let limit = 50;
    match query_readonly(conn, sql, limit + 1) {
        Ok((columns, rows)) => {
            let mut out = columns.join(" | ") + "\n";
            for row in rows.iter().take(limit) {
                out.push_str(
                    &row.iter()
                        .map(|v| v.as_deref().unwrap_or("NULL"))
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
                out.push('\n');
            }
            if rows.len() > limit {
                out.push_str(&format!("... (more than {} rows)\n", limit));
            }
            out
        }
        Err(e) => format!("Query error: {}", e),
    }
}

pub(super) fn explain_text(conn: &SqliteConn, sql: &str) -> String {
    match execute_query(conn, &format!("EXPLAIN QUERY PLAN {}", sql)) {
        Ok(qr) => {
            let mut out = String::from("EXPLAIN QUERY PLAN:\n");
            for row in &qr.rows {
                out.push_str(
                    &row.iter()
                        .map(|v| v.as_deref().unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
                out.push('\n');
            }
            out
        }
        Err(e) => format!("Explain error: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_readonly_rejects_writes_and_transaction_control() {
        let conn: SqliteConn =
            Arc::new(Mutex::new(rusqlite::Connection::open_in_memory().unwrap()));
        conn.lock()
            .unwrap()
            .execute_batch("CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);")
            .unwrap();
        for sql in [
            "BEGIN",
            "SAVEPOINT s",
            "COMMIT",
            "DELETE FROM t",
            "SELECT 1; DELETE FROM t",
        ] {
            assert!(
                query_readonly(&conn, sql, 10).is_err(),
                "{sql} should be rejected"
            );
        }
        let (cols, rows) = query_readonly(&conn, "SELECT x FROM t", 10).unwrap();
        assert_eq!(
            (cols, rows),
            (vec!["x".to_string()], vec![vec![Some("1".to_string())]])
        );
        assert!(conn.lock().unwrap().is_autocommit());
        assert!(readonly_query_text(&conn, "DROP TABLE t").starts_with("Query error"));
        assert_eq!(readonly_query_text(&conn, "SELECT x FROM t"), "x\n1\n");
    }
}
