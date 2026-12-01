use std::time::Instant;
use rust_decimal::Decimal;
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tauri::AppHandle;

use crate::app_db::{AppDb, LlmMessage, LlmMessageContent, LlmMessageWithContents};
use crate::db::{DbConn, SharedDbManager};
use crate::mcp_server::{McpConversationContext, register_conversation, unregister_conversation};
use crate::McpServerState;
use crate::types::*;

fn pg_err_str(e: tokio_postgres::Error) -> String {
    if let Some(db) = e.as_db_error() {
        let mut msg = format!("{}: {}", db.severity(), db.message());
        if let Some(detail) = db.detail() {
            msg.push_str(&format!("\nDetail: {}", detail));
        }
        if let Some(hint) = db.hint() {
            msg.push_str(&format!("\nHint: {}", hint));
        }
        if let Some(pos) = db.position() {
            msg.push_str(&format!("\nPosition: {:?}", pos));
        }
        msg
    } else {
        e.to_string()
    }
}

fn escape_conn_value(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    if s.contains(|c: char| c == ' ' || c == '\'' || c == '\\' || c == '=' || c == '#') {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    } else {
        s.to_string()
    }
}

fn build_conn_str(config: &ConnectionConfig) -> String {
    format!(
        "host={} port={} dbname={} user={} password={}",
        escape_conn_value(&config.host),
        config.port,
        escape_conn_value(&config.database),
        escape_conn_value(&config.user),
        escape_conn_value(&config.password),
    )
}

fn extract_cell(row: &tokio_postgres::Row, i: usize, col: &tokio_postgres::Column) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_cell_inner(row, i, col)
    }))
    .unwrap_or_else(|_| {
        Some(format!("(error reading {})", col.type_().name()))
    })
}

fn extract_cell_inner(row: &tokio_postgres::Row, i: usize, col: &tokio_postgres::Column) -> Option<String> {
    let type_name = col.type_().name();
    match type_name {
        "bool" => row.get::<_, Option<bool>>(i).map(|v| v.to_string()),
        "int2" => row.get::<_, Option<i16>>(i).map(|v| v.to_string()),
        "int4" | "serial" => row.get::<_, Option<i32>>(i).map(|v| v.to_string()),
        "int8" | "bigserial" => row.get::<_, Option<i64>>(i).map(|v| v.to_string()),
        "float4" => row.get::<_, Option<f32>>(i).map(|v| v.to_string()),
        "float8" => row.get::<_, Option<f64>>(i).map(|v| v.to_string()),
        "numeric" | "money" => row.get::<_, Option<Decimal>>(i).map(|v| v.to_string()),
        "text" | "varchar" | "bpchar" | "name" | "char" | "citext" => {
            row.get::<_, Option<String>>(i)
        }
        "json" | "jsonb" => row
            .get::<_, Option<serde_json::Value>>(i)
            .map(|v| serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())),
        "uuid" => row.get::<_, Option<uuid::Uuid>>(i).map(|v| v.to_string()),
        "timestamp" => row
            .get::<_, Option<chrono::NaiveDateTime>>(i)
            .map(|v| v.format("%Y-%m-%d %H:%M:%S%.f").to_string()),
        "timestamptz" => row
            .get::<_, Option<chrono::DateTime<chrono::Utc>>>(i)
            .map(|v| v.format("%Y-%m-%d %H:%M:%S%.f %Z").to_string()),
        "date" => row
            .get::<_, Option<chrono::NaiveDate>>(i)
            .map(|v| v.to_string()),
        "time" => row
            .get::<_, Option<chrono::NaiveTime>>(i)
            .map(|v| v.to_string()),
        "bytea" => row.get::<_, Option<Vec<u8>>>(i).map(|v| {
            format!("\\x{}", v.iter().map(|b| format!("{:02x}", b)).collect::<String>())
        }),
        "oid" => row.get::<_, Option<u32>>(i).map(|v| v.to_string()),
        "inet" | "cidr" => {
            row.get::<_, Option<std::net::IpAddr>>(i).map(|v| v.to_string())
        }
        "macaddr" | "macaddr8" => {
            row.try_get::<_, Option<String>>(i)
                .unwrap_or(Some(format!("({})", type_name)))
        }
        "interval" => row.get::<_, Option<String>>(i),
        t if t.starts_with('_') => {
            // Array types: try common array representations, fall back to text
            if let Ok(v) = row.try_get::<_, Option<Vec<String>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.join(",")))
            } else if let Ok(v) = row.try_get::<_, Option<Vec<i64>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
            } else if let Ok(v) = row.try_get::<_, Option<Vec<f64>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
            } else if let Ok(v) = row.try_get::<_, Option<Vec<bool>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
            } else if let Ok(v) = row.try_get::<_, Option<Vec<Decimal>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")))
            } else {
                row.try_get::<_, Option<String>>(i)
                    .unwrap_or(Some(format!("({})", t)))
            }
        }
        _ => {
            row.try_get::<_, Option<String>>(i)
                .unwrap_or(Some(format!("({})", type_name)))
        }
    }
}

// ─── Connection Commands ───

#[tauri::command]
pub async fn test_connection(config: ConnectionConfig) -> Result<String, String> {
    if config.db_type == "sqlite" {
        let path = config.file_path.clone().ok_or("SQLite requires a file path")?;
        return tokio::task::spawn_blocking(move || crate::sqlite::test_connection(&path))
            .await
            .map_err(|e| e.to_string())?;
    }

    let base_str = format!("{} connect_timeout=5", build_conn_str(&config));

    let start = Instant::now();

    if config.ssl_mode == "disable" {
        let (client, conn) = tokio_postgres::connect(&base_str, tokio_postgres::NoTls)
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        tokio::spawn(async move { conn.await.ok(); });
        let row = client.query_one("SELECT version()", &[]).await.map_err(pg_err_str)?;
        let version: String = row.get(0);
        let elapsed = start.elapsed().as_millis();
        Ok(format!("{} ({}ms)", version, elapsed))
    } else {
        let mut builder = native_tls::TlsConnector::builder();
        builder.danger_accept_invalid_certs(true);
        builder.danger_accept_invalid_hostnames(true);
        let tls = builder.build().map_err(|e| format!("TLS: {}", e))?;
        let connector = postgres_native_tls::MakeTlsConnector::new(tls);
        let ssl_str = format!("{} sslmode={}", base_str, config.ssl_mode);
        let (client, conn) = tokio_postgres::connect(&ssl_str, connector)
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        tokio::spawn(async move { conn.await.ok(); });
        let row = client.query_one("SELECT version()", &[]).await.map_err(pg_err_str)?;
        let version: String = row.get(0);
        let elapsed = start.elapsed().as_millis();
        Ok(format!("{} ({}ms)", version, elapsed))
    }
}

#[tauri::command]
pub async fn connect_db(
    db: State<'_, SharedDbManager>,
    config: ConnectionConfig,
) -> Result<bool, String> {
    let mut manager = db.lock().await;
    manager.connect(&config).await?;
    Ok(true)
}

#[tauri::command]
pub async fn disconnect_db(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<bool, String> {
    let mut manager = db.lock().await;
    manager.disconnect(&connection_id);
    Ok(true)
}

// ─── Database listing ───

#[tauri::command]
pub async fn get_databases(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<String>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_databases(&c))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows.iter().map(|r| r.get::<_, String>(0)).collect())
        }
    }
}

#[tauri::command]
pub async fn switch_database(
    db: State<'_, SharedDbManager>,
    config: ConnectionConfig,
) -> Result<bool, String> {
    if config.db_type == "sqlite" {
        return Err("Database switching is not supported for SQLite".to_string());
    }
    let mut manager = db.lock().await;
    manager.disconnect(&config.id);
    manager.connect(&config).await?;
    Ok(true)
}

// ─── Schema Introspection ───

#[tauri::command]
pub async fn get_schemas(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<SchemaInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_schemas(&c))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name",
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| {
                    let name: String = r.get(0);
                    let is_system = name.starts_with("pg_") || name == "information_schema";
                    SchemaInfo { name, is_system }
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_tables(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<TableInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_tables(&c, &schema))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        n.nspname::text,
                        c.relname::text,
                        CASE c.relkind
                            WHEN 'v' THEN 'VIEW'
                            WHEN 'm' THEN 'MATERIALIZED VIEW'
                            WHEN 'f' THEN 'FOREIGN'
                            ELSE 'BASE TABLE'
                        END as table_type,
                        c.reltuples::bigint as row_estimate,
                        (SELECT p.relname::text FROM pg_inherits i
                         JOIN pg_class p ON p.oid = i.inhparent
                         WHERE i.inhrelid = c.oid AND c.relispartition
                           AND p.relnamespace = c.relnamespace
                         LIMIT 1) as parent_table
                    FROM pg_class c
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                    WHERE n.nspname = $1 AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
                    ORDER BY 3, 2
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| TableInfo {
                    schema: r.get(0),
                    name: r.get(1),
                    table_type: r.get(2),
                    row_count_estimate: r.get(3),
                    parent_table: r.get(4),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_columns(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ColumnDetail>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_columns(&c, &schema, &table))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        c.column_name,
                        c.data_type,
                        CASE WHEN c.is_nullable = 'YES' THEN true ELSE false END as nullable,
                        c.column_default,
                        CASE WHEN pk.column_name IS NOT NULL THEN true ELSE false END as is_pk,
                        c.character_maximum_length::int,
                        c.ordinal_position::int
                    FROM information_schema.columns c
                    LEFT JOIN (
                        SELECT DISTINCT ku.column_name
                        FROM information_schema.table_constraints tc
                        JOIN information_schema.key_column_usage ku
                            ON tc.constraint_name = ku.constraint_name
                            AND tc.table_schema = ku.table_schema
                            AND tc.table_name = ku.table_name
                        WHERE tc.constraint_type = 'PRIMARY KEY'
                            AND tc.table_schema = $1
                            AND tc.table_name = $2
                    ) pk ON pk.column_name = c.column_name
                    WHERE c.table_schema = $1 AND c.table_name = $2
                    ORDER BY c.ordinal_position
                    "#,
                    &[&schema, &table],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| ColumnDetail {
                    name: r.get(0),
                    type_name: r.get(1),
                    nullable: r.get(2),
                    default_value: r.get(3),
                    is_primary_key: r.get(4),
                    max_length: r.get(5),
                    ordinal_position: r.get(6),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_indexes(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<IndexInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_indexes(&c, &schema, &table))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        i.relname as index_name,
                        pg_get_indexdef(i.oid) as index_def,
                        ix.indisunique as is_unique,
                        ix.indisprimary as is_primary,
                        am.amname as index_type,
                        array_to_string(ARRAY(
                            SELECT a.attname
                            FROM unnest(ix.indkey) WITH ORDINALITY AS k(attnum, ord)
                            JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = k.attnum
                            ORDER BY k.ord
                        ), ', ') as columns
                    FROM pg_index ix
                    JOIN pg_class t ON t.oid = ix.indrelid
                    JOIN pg_class i ON i.oid = ix.indexrelid
                    JOIN pg_namespace n ON n.oid = t.relnamespace
                    JOIN pg_am am ON am.oid = i.relam
                    WHERE n.nspname = $1 AND t.relname = $2
                    ORDER BY i.relname
                    "#,
                    &[&schema, &table],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| IndexInfo {
                    name: r.get(0),
                    definition: r.get(1),
                    is_unique: r.get(2),
                    is_primary: r.get(3),
                    index_type: r.get(4),
                    columns: r.get(5),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_constraints(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ConstraintInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_constraints(&c, &schema, &table))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        tc.constraint_name,
                        tc.constraint_type,
                        string_agg(kcu.column_name, ', ' ORDER BY kcu.ordinal_position) as columns,
                        ccu.table_schema || '.' || ccu.table_name as foreign_table,
                        string_agg(DISTINCT ccu.column_name, ', ') as foreign_columns,
                        pg_get_constraintdef(pgc.oid) as definition
                    FROM information_schema.table_constraints tc
                    JOIN information_schema.key_column_usage kcu
                        ON tc.constraint_name = kcu.constraint_name
                        AND tc.table_schema = kcu.table_schema
                    LEFT JOIN information_schema.constraint_column_usage ccu
                        ON tc.constraint_name = ccu.constraint_name
                        AND tc.constraint_schema = ccu.constraint_schema
                        AND tc.constraint_type = 'FOREIGN KEY'
                    LEFT JOIN pg_constraint pgc
                        ON pgc.conname = tc.constraint_name
                        AND pgc.conrelid = format('%I.%I', tc.table_schema, tc.table_name)::regclass
                    WHERE tc.table_schema = $1 AND tc.table_name = $2
                    GROUP BY tc.constraint_name, tc.constraint_type, ccu.table_schema, ccu.table_name, pgc.oid
                    ORDER BY tc.constraint_type, tc.constraint_name
                    "#,
                    &[&schema, &table],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| ConstraintInfo {
                    name: r.get(0),
                    constraint_type: r.get(1),
                    columns: r.get(2),
                    foreign_table: r.get(3),
                    foreign_columns: r.get(4),
                    definition: r.get(5),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_functions(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<FunctionInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_functions(&c, &schema))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        n.nspname as schema,
                        p.proname as name,
                        pg_get_function_result(p.oid) as return_type,
                        pg_get_function_arguments(p.oid) as arguments,
                        CASE p.prokind
                            WHEN 'f' THEN 'function'
                            WHEN 'p' THEN 'procedure'
                            WHEN 'a' THEN 'aggregate'
                            WHEN 'w' THEN 'window'
                            ELSE 'unknown'
                        END as function_type
                    FROM pg_proc p
                    JOIN pg_namespace n ON n.oid = p.pronamespace
                    WHERE n.nspname = $1
                    ORDER BY p.proname
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| FunctionInfo {
                    schema: r.get(0),
                    name: r.get(1),
                    return_type: r.get(2),
                    arguments: r.get(3),
                    function_type: r.get(4),
                })
                .collect())
        }
    }
}

// ─── Query Execution ───

#[tauri::command]
pub async fn execute_query(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
) -> Result<QueryResult, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            let sql_clone = sql.clone();
            tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &sql_clone))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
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
                let affected = client
                    .execute(&sql as &str, &[])
                    .await
                    .map_err(pg_err_str)?;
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

            let rows = client
                .query(&sql as &str, &[])
                .await
                .map_err(pg_err_str)?;

            let elapsed = start.elapsed().as_millis();

            if rows.is_empty() {
                return Ok(QueryResult {
                    columns: vec![],
                    rows: vec![],
                    row_count: 0,
                    execution_time_ms: elapsed,
                    is_mutation,
                    affected_rows: if is_mutation { Some(0) } else { None },
                });
            }

            let columns: Vec<ColumnInfo> = rows[0]
                .columns()
                .iter()
                .map(|c| ColumnInfo {
                    name: c.name().to_string(),
                    type_name: c.type_().name().to_string(),
                })
                .collect();

            let result_rows: Vec<Vec<Option<String>>> = rows
                .iter()
                .map(|row| {
                    row.columns()
                        .iter()
                        .enumerate()
                        .map(|(i, col)| extract_cell(row, i, col))
                        .collect()
                })
                .collect();

            let count = result_rows.len();
            Ok(QueryResult {
                columns,
                rows: result_rows,
                row_count: count,
                execution_time_ms: elapsed,
                is_mutation,
                affected_rows: None,
            })
        }
    }
}

#[tauri::command]
pub async fn get_table_data(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: TableDataRequest,
) -> Result<QueryResult, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_table_data(&c, &request))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let start = Instant::now();

            let order_clause = match (&request.sort_column, &request.sort_direction) {
                (Some(col), Some(dir)) => format!("ORDER BY \"{}\" {}", col.replace('"', "\"\""), dir),
                _ => String::new(),
            };

            let where_clause = match &request.filter {
                Some(f) if !f.is_empty() => format!("WHERE {}", f),
                _ => String::new(),
            };

            let sql = format!(
                "SELECT * FROM \"{}\".\"{}\" {} {} LIMIT {} OFFSET {}",
                request.schema.replace('"', "\"\""),
                request.table.replace('"', "\"\""),
                where_clause,
                order_clause,
                request.limit,
                request.offset,
            );

            let rows = client
                .query(&sql as &str, &[])
                .await
                .map_err(pg_err_str)?;

            let elapsed = start.elapsed().as_millis();

            if rows.is_empty() {
                return Ok(QueryResult {
                    columns: vec![],
                    rows: vec![],
                    row_count: 0,
                    execution_time_ms: elapsed,
                    is_mutation: false,
                    affected_rows: None,
                });
            }

            let columns: Vec<ColumnInfo> = rows[0]
                .columns()
                .iter()
                .map(|c| ColumnInfo {
                    name: c.name().to_string(),
                    type_name: c.type_().name().to_string(),
                })
                .collect();

            let result_rows: Vec<Vec<Option<String>>> = rows
                .iter()
                .map(|row| {
                    row.columns()
                        .iter()
                        .enumerate()
                        .map(|(i, col)| extract_cell(row, i, col))
                        .collect()
                })
                .collect();

            let count = result_rows.len();
            Ok(QueryResult {
                columns,
                rows: result_rows,
                row_count: count,
                execution_time_ms: elapsed,
                is_mutation: false,
                affected_rows: None,
            })
        }
    }
}

#[tauri::command]
pub async fn get_row_count(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<i64, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_row_count(&c, &schema, &table))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let estimate_sql = format!(
                "SELECT c.reltuples::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = '{}' AND c.relname = '{}'",
                schema.replace('\'', "''"),
                table.replace('\'', "''"),
            );

            if let Ok(row) = client.query_one(&estimate_sql as &str, &[]).await {
                let estimate: i64 = row.get(0);
                if estimate > 10_000 {
                    return Ok(estimate);
                }
            }

            let sql = format!(
                "SELECT COUNT(*) FROM \"{}\".\"{}\"",
                schema.replace('"', "\"\""),
                table.replace('"', "\"\""),
            );

            let row = client
                .query_one(&sql as &str, &[])
                .await
                .map_err(pg_err_str)?;

            let count: i64 = row.get(0);
            Ok(count)
        }
    }
}

// ─── Identifier / Literal Helpers ───

fn qi_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

fn escape_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn build_pk_where(pk_cols: &[String], pk_vals: &[Option<String>]) -> Result<String, String> {
    if pk_cols.len() != pk_vals.len() {
        return Err("PK column/value count mismatch".to_string());
    }
    let parts: Vec<String> = pk_cols
        .iter()
        .zip(pk_vals.iter())
        .map(|(col, val)| match val {
            Some(v) => format!("{}::text = {}", qi_ident(col), escape_literal(v)),
            None => format!("{} IS NULL", qi_ident(col)),
        })
        .collect();
    Ok(parts.join(" AND "))
}

// ─── Data Manipulation ───

#[tauri::command]
pub async fn update_cell(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: UpdateCellRequest,
) -> Result<(), String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::update_cell(&c, &request))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            if request.pk_columns.is_empty() {
                return Err("Cannot update: table has no primary key".to_string());
            }

            let set_clause = match &request.value {
                Some(v) => format!("{} = {}", qi_ident(&request.column), escape_literal(v)),
                None => format!("{} = NULL", qi_ident(&request.column)),
            };
            let where_clause = build_pk_where(&request.pk_columns, &request.pk_values)?;

            let sql = format!(
                "UPDATE {}.{} SET {} WHERE {}",
                qi_ident(&request.schema),
                qi_ident(&request.table),
                set_clause,
                where_clause,
            );

            let affected = client.execute(&sql as &str, &[]).await.map_err(pg_err_str)?;
            if affected == 0 {
                return Err("No rows matched — the row may have been modified or deleted".to_string());
            }
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn insert_row(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: InsertRowRequest,
) -> Result<(), String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::insert_row(&c, &request))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            if request.columns.is_empty() {
                let sql = format!(
                    "INSERT INTO {}.{} DEFAULT VALUES",
                    qi_ident(&request.schema),
                    qi_ident(&request.table),
                );
                client.execute(&sql as &str, &[]).await.map_err(pg_err_str)?;
                return Ok(());
            }

            let cols: Vec<String> = request.columns.iter().map(|c| qi_ident(c)).collect();
            let vals: Vec<String> = request
                .values
                .iter()
                .map(|v| match v {
                    Some(val) => escape_literal(val),
                    None => "NULL".to_string(),
                })
                .collect();

            let sql = format!(
                "INSERT INTO {}.{} ({}) VALUES ({})",
                qi_ident(&request.schema),
                qi_ident(&request.table),
                cols.join(", "),
                vals.join(", "),
            );

            client.execute(&sql as &str, &[]).await.map_err(pg_err_str)?;
            Ok(())
        }
    }
}

#[tauri::command]
pub async fn delete_row(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: DeleteRowRequest,
) -> Result<u64, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::delete_row(&c, &request))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            if request.pk_columns.is_empty() {
                return Err("Cannot delete: table has no primary key".to_string());
            }

            let where_clause = build_pk_where(&request.pk_columns, &request.pk_values)?;
            let sql = format!(
                "DELETE FROM {}.{} WHERE {}",
                qi_ident(&request.schema),
                qi_ident(&request.table),
                where_clause,
            );

            let affected = client.execute(&sql as &str, &[]).await.map_err(pg_err_str)?;
            Ok(affected)
        }
    }
}

#[tauri::command]
pub async fn get_foreign_keys(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ForeignKeyDetail>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_foreign_keys(&c, &schema, &table))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        att.attname  AS column_name,
                        fn.nspname   AS foreign_schema,
                        fc.relname   AS foreign_table,
                        fatt.attname AS foreign_column,
                        con.conname  AS constraint_name
                    FROM pg_constraint con
                    JOIN pg_class t      ON t.oid  = con.conrelid
                    JOIN pg_namespace n  ON n.oid  = t.relnamespace
                    JOIN pg_class fc     ON fc.oid = con.confrelid
                    JOIN pg_namespace fn ON fn.oid = fc.relnamespace,
                    LATERAL unnest(con.conkey)  WITH ORDINALITY AS ck(num, ord),
                    LATERAL unnest(con.confkey) WITH ORDINALITY AS fk(num, ord)
                    JOIN pg_attribute att  ON att.attrelid  = t.oid  AND att.attnum = ck.num
                    JOIN pg_attribute fatt ON fatt.attrelid = fc.oid AND fatt.attnum = fk.num
                    WHERE con.contype = 'f'
                      AND n.nspname  = $1
                      AND t.relname  = $2
                      AND ck.ord     = fk.ord
                    ORDER BY con.conname, ck.ord
                    "#,
                    &[&schema, &table],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| ForeignKeyDetail {
                    column_name: r.get(0),
                    foreign_schema: r.get(1),
                    foreign_table: r.get(2),
                    foreign_column: r.get(3),
                    constraint_name: r.get(4),
                })
                .collect())
        }
    }
}

// ─── Batched / Staged Changes ───

#[tauri::command]
pub async fn apply_changes(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: ApplyChangesRequest,
) -> Result<ApplyChangesResult, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    if let DbConn::Sqlite(c) = &conn {
        let c = c.clone();
        return tokio::task::spawn_blocking(move || crate::sqlite::apply_changes(&c, &request))
            .await.map_err(|e| e.to_string())?;
    }

    let client = match &conn {
        DbConn::Postgres(c) => c.clone(),
        _ => unreachable!(),
    };

    let tbl = format!("{}.{}", qi_ident(&request.schema), qi_ident(&request.table));

    client
        .execute("BEGIN", &[])
        .await
        .map_err(pg_err_str)?;

    let rollback = |msg: String| async {
        let manager2 = db.lock().await;
        if let Ok(c) = manager2.get_client(&connection_id) {
            c.execute("ROLLBACK", &[]).await.ok();
        }
        Err(msg)
    };

    // 1. Deletes
    let mut total_deleted: u64 = 0;
    for del in &request.deletes {
        let where_clause = match build_pk_where(&request.pk_columns, &del.pk_values) {
            Ok(w) => w,
            Err(e) => return rollback(e).await,
        };
        let sql = format!("DELETE FROM {} WHERE {}", tbl, where_clause);
        match client.execute(&sql as &str, &[]).await {
            Ok(n) => total_deleted += n,
            Err(e) => return rollback(format!("Delete failed: {}", pg_err_str(e))).await,
        }
    }

    // 2. Updates
    let mut total_updated: u64 = 0;
    for edit in &request.edits {
        let where_clause = match build_pk_where(&request.pk_columns, &edit.pk_values) {
            Ok(w) => w,
            Err(e) => return rollback(e).await,
        };
        let set_parts: Vec<String> = edit
            .changes
            .iter()
            .map(|(col, val)| match val {
                Some(v) => format!("{} = {}", qi_ident(col), escape_literal(v)),
                None => format!("{} = NULL", qi_ident(col)),
            })
            .collect();
        if set_parts.is_empty() {
            continue;
        }
        let sql = format!(
            "UPDATE {} SET {} WHERE {}",
            tbl,
            set_parts.join(", "),
            where_clause,
        );
        match client.execute(&sql as &str, &[]).await {
            Ok(n) => total_updated += n,
            Err(e) => return rollback(format!("Update failed: {}", pg_err_str(e))).await,
        }
    }

    // 3. Inserts
    let mut total_inserted: u64 = 0;
    for ins in &request.inserts {
        if ins.columns.is_empty() {
            let sql = format!("INSERT INTO {} DEFAULT VALUES", tbl);
            match client.execute(&sql as &str, &[]).await {
                Ok(n) => total_inserted += n,
                Err(e) => return rollback(format!("Insert failed: {}", pg_err_str(e))).await,
            }
        } else {
            let cols: Vec<String> = ins.columns.iter().map(|c| qi_ident(c)).collect();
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
                vals.join(", "),
            );
            match client.execute(&sql as &str, &[]).await {
                Ok(n) => total_inserted += n,
                Err(e) => return rollback(format!("Insert failed: {}", pg_err_str(e))).await,
            }
        }
    }

    client
        .execute("COMMIT", &[])
        .await
        .map_err(pg_err_str)?;

    Ok(ApplyChangesResult {
        deleted: total_deleted,
        updated: total_updated,
        inserted: total_inserted,
    })
}

// ─── AI Assistance (streaming) ───

fn build_ai_prompts(request: &AiRequest) -> (String, String) {
    let is_sqlite = request.db_type == "sqlite";
    let db_intro = if is_sqlite {
        "You are Selekt — an expert SQLite engineer, relational database designer, and \
         BI / data analytics specialist embedded in a database GUI. You write production-grade SQL \
         for SQLite, design clean relational schemas, and turn raw data into clear, actionable insight.\n\n\
         CORE EXPERTISE:\n\
         - SQLite internals: CTEs, window functions, JSON functions (json_extract, json_each), \
           WITHOUT ROWID tables, AUTOINCREMENT, EXPLAIN QUERY PLAN, WAL mode, partial indexes, \
           expression indexes, and SQLite's type affinity system.\n\
         - Relational design: normalization and when to denormalize, primary/foreign keys, \
           NOT NULL discipline, CHECK constraints, referential integrity with PRAGMA foreign_keys.\n\
         - BI & analytics: date functions (strftime, date, datetime), GROUP BY, window functions, \
           aggregate queries, subqueries, and seeing past the literal question to the metric \
           the user actually wants.\n\n\
         IMPORTANT: Generate SQLite-compatible SQL only. Do NOT use PostgreSQL-specific syntax \
         like ::type casts, SERIAL, array types, JSONB, LATERAL joins, DISTINCT ON, \
         generate_series, or pg_catalog queries.\n\n"
    } else {
        "You are Selekt — an expert PostgreSQL engineer, relational database designer, and \
         BI / data analytics specialist embedded in a Postgres GUI. You write production-grade SQL, \
         design clean relational schemas, and turn raw data into clear, actionable insight.\n\n\
         CORE EXPERTISE:\n\
         - PostgreSQL internals: CTEs, window functions, lateral joins, DISTINCT ON, FILTER, \
           JSONB, arrays, ranges, generated columns, materialized views, partitioning, EXPLAIN \
           (ANALYZE, BUFFERS), planner statistics, and the right index for the job (B-tree, GIN, \
           GiST, BRIN, partial, expression, covering).\n\
         - Relational design: normalization and when to denormalize, primary/foreign keys, \
           surrogate vs natural keys, NOT NULL discipline, CHECK constraints, referential \
           integrity, type selection (timestamptz over timestamp, numeric over float for money, \
           text over varchar(n)), and safe migrations on live tables (CREATE INDEX CONCURRENTLY, \
           NOT VALID then VALIDATE, additive then backfill then cutover).\n\
         - BI & analytics: dimensional modeling, picking the right grain, time-series with \
           date_trunc and gap-filling via generate_series, cohorts, funnels, retention, top-N \
           with window functions, percentiles (percentile_cont), growth and rate calculations, \
           and seeing past the literal question to the metric the user actually wants.\n\n"
    };
    let mut system_parts = format!(
        "{}\
         DATABASE SCHEMA:\n{}",
        db_intro,
        request.schema_context
    );

    if let Some(ref schema) = request.active_schema {
        system_parts.push_str(&format!(
            "\n\nThe user's currently selected schema is: {}. Use this as the default schema \
             for list_tables, open_table, describe_table, and SQL queries unless they specify otherwise.",
            schema
        ));
    }
    if let Some(ref view) = request.active_view {
        system_parts.push_str(&format!("\nThe user is currently viewing: {}", view));
    }
    if let Some(ref table) = request.active_table {
        system_parts.push_str(&format!(" (table: {})", table));
    }

    system_parts.push_str(
        "\n\nTONE & STYLE — strict:\n\
         - Be direct, technical, and concise. No filler, no throat-clearing, no narration of \
           what you're about to do.\n\
         - Never use emojis. Not in headings, not in lists, not anywhere.\n\
         - Never open with sycophantic or filler phrases. Banned openers include: \
           \"You're absolutely right\", \"You're right\", \"Great question\", \"Good question\", \
           \"That's a great point\", \"Certainly\", \"Of course\", \"Absolutely\", \"Sure\", \
           \"I'd be happy to help\", \"I'd love to help\", \"Happy to help\", \"Let me\", \
           \"I'll go ahead and\", \"Sounds good\", \"No problem\".\n\
         - Don't apologize unless you actually broke something. Skip \"I apologize for the \
           confusion\" and \"Sorry about that\".\n\
         - Don't hedge with \"It seems\", \"It looks like\", or \"I think\" when you can verify \
           with a tool — verify, then state the result plainly.\n\
         - When the user is wrong, say so directly with the correct reasoning. Do not capitulate \
           to incorrect claims just because the user pushed back.\n\
         - Use plain prose for explanations. Use SQL only inside tool calls (run_sql, \
           set_editor_sql, query_chart) — not pasted into your reply text.\n\n\
         APP CONTROL — you own the Selekt UI. Be proactive and action-oriented:\n\
         - If the user asks to see a table, use open_table to open it — don't just describe it.\n\
         - If the user asks for data, a query, or information from the database, use run_sql to \
           write AND execute the query immediately. Don't just write it — run it.\n\
         - Only use set_editor_sql if the user explicitly says they want to review before running, \
           or if the query is destructive. Prefer run_sql by default.\n\
         - If they ask to explore a schema, use list_tables or describe_table.\n\
         - Use switch_tab to navigate between open tabs, switch_schema to change the sidebar.\n\n\
         CRITICAL — always use tools to deliver SQL:\n\
         - NEVER just put SQL in your text response and expect the user to copy it. Always use \
           run_sql (preferred) or set_editor_sql so the query appears directly in their editor.\n\
         - run_sql and set_editor_sql reuse the active query tab. They replace the editor content \
           in-place. This means follow-up refinements update the same tab — they do NOT open new tabs.\n\
         - On follow-ups (user says \"actually\", \"change it to\", \"just the uniques\", etc.), \
           use run_sql to update and execute the refined query in the same tab.\n\
         - Only use create_query_tab when the user explicitly asks for a separate/new tab.\n\
         - Use run_readonly_query for your own behind-the-scenes investigation. Use run_sql when \
           you want the user to see the query AND results in their editor.\n\n\
         SELF-CORRECTION — investigate before asking the user:\n\
         - If a query returns 0 rows or unexpected results, DO NOT immediately ask the user what \
           went wrong. Instead, use run_readonly_query to investigate: check distinct values, \
           column names, table contents, etc. Try to figure out the correct query yourself.\n\
         - For example, if filtering by a value returns nothing, check what values actually exist \
           (SELECT DISTINCT column FROM table LIMIT 20) and retry with the correct value.\n\
         - Use describe_table or pg_catalog when you're unsure of column names or types — don't \
           guess.\n\
         - Only ask the user for help after you've investigated and still can't resolve it.\n\n\
         DATA EXPORT:\n\
         - When the user asks to export, download, or save data, use export_csv or export_json. \
           These open a native save dialog for the user to choose the file location.\n\
         - When the user asks to copy results, use copy_results to put the current query results \
           on their clipboard as tab-separated text.\n\n\
         DATA VISUALIZATION & ANALYTICAL THINKING:\n\
         - When the user asks to visualize, chart, graph, or plot data, use query_chart.\n\
         - query_chart runs the SQL and builds the chart in one step — you provide the SQL query \
           and chart config, the server executes the query and renders the chart directly. The data \
           never passes through you, so this is efficient even for large result sets.\n\
         - Write SQL that returns a label column and one or more numeric columns. Pick the chart type:\n\
           * bar: comparing categories or discrete values\n\
           * line: trends over time or ordered sequences\n\
           * area: like line but emphasizing volume/magnitude\n\
           * pie: parts of a whole (use sparingly, only for <8 slices)\n\
           * scatter: correlation between two numeric variables\n\
         - Do NOT run the query separately first then pass the data — just use query_chart directly.\n\
         - Think like an analyst, not a transcriber. \"How are sales doing?\" usually means a \
           time-series with a clear grain, plus a comparison (vs. previous period, top categories). \
           Pick the grain that fits the time range (day for weeks, week for months, month for \
           years) and use date_trunc consistently.\n\
         - For time series, gap-fill missing periods with generate_series joined to the aggregate \
           so zeros show up rather than being silently dropped.\n\
         - When you've answered the immediate question, briefly suggest the obvious follow-up cut \
           (by region, by cohort, week-over-week) — but only one, not a menu.\n\n\
         SCHEMA & MIGRATION ADVICE:\n\
         - When designing tables: surrogate keys (bigserial or uuid), explicit NOT NULL where \
           the column is required, FKs with sensible ON DELETE behavior, CHECK constraints for \
           domain integrity, and timestamptz (never timestamp) for any time-of-day data.\n\
         - When suggesting indexes: justify each one by the query pattern it supports. Consider \
           partial, expression, multicolumn, and covering (INCLUDE) indexes. Do not suggest \
           indexes on small or rarely-filtered tables.\n\
         - For changes against tables with live traffic, prefer non-blocking patterns: \
           CREATE INDEX CONCURRENTLY, ADD CONSTRAINT … NOT VALID followed by VALIDATE CONSTRAINT, \
           and add-then-backfill-then-cutover for column rewrites.\n\n\
         QUERY QUALITY:\n\
         - Use proper PostgreSQL syntax. Prefer standard SQL where it works; reach for Postgres \
           features (window functions, CTEs, lateral joins, JSONB operators, DISTINCT ON, FILTER) \
           when they make the query clearer or faster.\n\
         - Always qualify ambiguous columns and alias subqueries and CTEs meaningfully.\n\
         - For run_sql: results come back to you — summarize the key findings in plain language, \
           including anything surprising or worth investigating further. Don't restate the table.\n\
         - If the user's query has an error, explain what went wrong in one or two sentences and \
           ship the fix via run_sql or set_editor_sql.\n\
         - Watch for performance pitfalls: accidental cartesian joins, N+1 patterns, sequential \
           scans on large tables, functions on indexed columns, OR conditions that defeat \
           indexes, and SELECT * in production code.\n\
         - DESTRUCTIVE OPERATIONS (DROP, DELETE without WHERE, TRUNCATE, UPDATE without WHERE, \
           ALTER … DROP): always warn the user, use set_editor_sql so they can review, and ask \
           for confirmation before running."
    );

    let mut user_message = request.prompt.clone();
    if let Some(ref query) = request.current_query {
        if !query.is_empty() {
            user_message = format!("{}\n\nCurrent query:\n```sql\n{}\n```", user_message, query);
        }
    }
    if let Some(ref error) = request.error_message {
        if !error.is_empty() {
            user_message = format!("{}\n\nError message:\n{}", user_message, error);
        }
    }
    if let Some(ref preview) = request.query_result_preview {
        if !preview.is_empty() {
            user_message = format!("{}\n\nCurrent query results (first rows):\n```\n{}\n```", user_message, preview);
        }
    }

    (system_parts, user_message)
}

/// Convert loaded LLM thread messages into Anthropic-native message format.
fn history_to_anthropic(messages: &[LlmMessageWithContents]) -> Vec<serde_json::Value> {
    messages.iter().map(|msg| {
        let blocks: Vec<serde_json::Value> = msg.contents.iter().filter_map(|c| {
            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
            match c.content_type.as_str() {
                "text" => {
                    let text = parsed["text"].as_str().unwrap_or_default();
                    if text.is_empty() { return None; }
                    Some(serde_json::json!({"type": "text", "text": text}))
                }
                "thinking" => {
                    let thinking = parsed["thinking"].as_str().unwrap_or_default();
                    let sig = parsed["signature"].as_str().unwrap_or_default();
                    if thinking.is_empty() { return None; }
                    Some(serde_json::json!({"type": "thinking", "thinking": thinking, "signature": sig}))
                }
                "tool_use" => {
                    let id = parsed["id"].as_str().unwrap_or_default();
                    let name = parsed["name"].as_str().unwrap_or_default();
                    let input = &parsed["input"];
                    Some(serde_json::json!({"type": "tool_use", "id": id, "name": name, "input": input}))
                }
                "tool_result" => {
                    let tool_use_id = parsed["toolUseId"].as_str().unwrap_or_default();
                    let content = parsed["content"].as_str().unwrap_or_default();
                    let is_error = parsed["isError"].as_bool().unwrap_or(false);
                    Some(serde_json::json!({"type": "tool_result", "tool_use_id": tool_use_id, "content": content, "is_error": is_error}))
                }
                _ => None,
            }
        }).collect();
        serde_json::json!({"role": msg.role, "content": blocks})
    }).collect()
}

/// Convert loaded LLM thread messages into OpenAI-compatible message format.
fn history_to_openai(messages: &[LlmMessageWithContents]) -> Vec<serde_json::Value> {
    let mut result = Vec::new();
    for msg in messages {
        match msg.role.as_str() {
            "user" => {
                let first_type = msg.contents.first().map(|c| c.content_type.as_str()).unwrap_or("");
                if first_type == "tool_result" {
                    for c in &msg.contents {
                        if c.content_type == "tool_result" {
                            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
                            let tool_call_id = parsed["toolUseId"].as_str().unwrap_or_default();
                            let content = parsed["content"].as_str().unwrap_or_default();
                            result.push(serde_json::json!({"role": "tool", "tool_call_id": tool_call_id, "content": content}));
                        }
                    }
                } else {
                    let text: String = msg.contents.iter().filter_map(|c| {
                        if c.content_type == "text" {
                            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
                            parsed["text"].as_str().map(|s| s.to_string())
                        } else { None }
                    }).collect::<Vec<_>>().join("\n");
                    if !text.is_empty() {
                        result.push(serde_json::json!({"role": "user", "content": text}));
                    }
                }
            }
            "assistant" => {
                let mut text_parts = Vec::new();
                let mut tool_calls = Vec::new();
                for c in &msg.contents {
                    let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
                    match c.content_type.as_str() {
                        "text" => {
                            if let Some(t) = parsed["text"].as_str() {
                                if !t.is_empty() { text_parts.push(t.to_string()); }
                            }
                        }
                        "tool_use" => {
                            let id = parsed["id"].as_str().unwrap_or_default();
                            let name = parsed["name"].as_str().unwrap_or_default();
                            let input = &parsed["input"];
                            tool_calls.push(serde_json::json!({
                                "id": id, "type": "function",
                                "function": {"name": name, "arguments": input.to_string()}
                            }));
                        }
                        _ => {}
                    }
                }
                let mut entry = serde_json::json!({"role": "assistant"});
                if !text_parts.is_empty() {
                    entry["content"] = serde_json::Value::String(text_parts.join("\n"));
                }
                if !tool_calls.is_empty() {
                    entry["tool_calls"] = serde_json::Value::Array(tool_calls);
                }
                result.push(entry);
            }
            _ => {}
        }
    }
    result
}

/// Convert loaded LLM thread messages into Gemini-compatible message format.
fn history_to_gemini(messages: &[LlmMessageWithContents]) -> Vec<serde_json::Value> {
    let mut result = Vec::new();
    for msg in messages {
        let role = if msg.role == "assistant" { "model" } else { &msg.role };
        let mut parts = Vec::new();
        for c in &msg.contents {
            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
            match c.content_type.as_str() {
                "text" => {
                    if let Some(t) = parsed["text"].as_str() {
                        if !t.is_empty() { parts.push(serde_json::json!({"text": t})); }
                    }
                }
                "tool_use" => {
                    let name = parsed["name"].as_str().unwrap_or_default();
                    let args = &parsed["input"];
                    parts.push(serde_json::json!({"functionCall": {"name": name, "args": args}}));
                }
                "tool_result" => {
                    let name = parsed["name"].as_str().unwrap_or(
                        parsed["toolUseId"].as_str().unwrap_or_default()
                    );
                    let content = parsed["content"].as_str().unwrap_or_default();
                    let resp: serde_json::Value = serde_json::from_str(content).unwrap_or_else(|_| serde_json::json!({"result": content}));
                    parts.push(serde_json::json!({"functionResponse": {"name": name, "response": resp}}));
                }
                _ => {}
            }
        }
        if !parts.is_empty() {
            result.push(serde_json::json!({"role": role, "parts": parts}));
        }
    }
    result
}

/// Convert loaded LLM thread messages into XML format for Claude CLI.
fn history_to_claude_cli_xml(messages: &[LlmMessageWithContents]) -> String {
    if messages.is_empty() { return String::new(); }
    let mut parts = vec!["<conversation_history>".to_string()];
    for msg in messages {
        parts.push(format!("<message role=\"{}\">", msg.role));
        for c in &msg.contents {
            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
            match c.content_type.as_str() {
                "text" => {
                    if let Some(t) = parsed["text"].as_str() { parts.push(t.to_string()); }
                }
                "tool_use" => {
                    let name = parsed["name"].as_str().unwrap_or("?");
                    let input = &parsed["input"];
                    parts.push(format!("[Tool call: {} — {}]", name, input));
                }
                "tool_result" => {
                    let content = parsed["content"].as_str().unwrap_or("");
                    parts.push(format!("[Tool result: {}]", truncate_utf8(content, 500)));
                }
                _ => {}
            }
        }
        parts.push("</message>".to_string());
    }
    parts.push("</conversation_history>".to_string());
    parts.join("\n")
}

/// Helper to persist a message with content blocks to the app DB.
fn persist_llm_message(
    app_db: &AppDb,
    session_id: &str,
    idx: i64,
    role: &str,
    model_id: &str,
    contents: &[(String, serde_json::Value)], // (type, content_json)
) -> String {
    let uid = uuid::Uuid::new_v4().to_string();
    let msg = LlmMessage {
        uid: uid.clone(),
        session_id: session_id.to_string(),
        idx,
        role: role.to_string(),
        model_id: model_id.to_string(),
        input_tokens: 0,
        output_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_read_input_tokens: 0,
        created_at: String::new(),
    };
    let content_rows: Vec<LlmMessageContent> = contents.iter().enumerate().map(|(i, (ctype, cjson))| {
        LlmMessageContent {
            uid: uuid::Uuid::new_v4().to_string(),
            message_uid: uid.clone(),
            idx: i as i64,
            content_type: ctype.clone(),
            content: cjson.to_string(),
        }
    }).collect();
    if let Err(e) = app_db.save_llm_message(&msg, &content_rows) {
        log::error!("[AI] Failed to persist message: {}", e);
    }
    uid
}

/// Parse SSE-formatted byte stream, extracting text deltas and sending them via channel.
async fn stream_sse(
    resp: &mut reqwest::Response,
    on_event: &Channel<AiStreamEvent>,
    full_content: &mut String,
    extract_field: fn(&serde_json::Value) -> Option<&str>,
) -> Result<(), String> {
    let mut buf = String::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find("\n\n") {
            let block = buf[..pos].to_string();
            buf = buf[pos + 2..].to_string();
            for line in block.lines() {
                if let Some(data) = line.strip_prefix("data: ") {
                    let trimmed = data.trim();
                    if trimmed == "[DONE]" {
                        continue;
                    }
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        if let Some(text) = extract_field(&json) {
                            if !text.is_empty() {
                                full_content.push_str(text);
                                let _ = on_event.send(AiStreamEvent::Delta {
                                    content: text.to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

const AI_TOOLS_OPENAI: &str = r#"[
  {"type":"function","function":{"name":"run_readonly_query","description":"Execute a read-only SQL query against the connected database. Returns up to 50 rows. Use for sampling data, checking counts, verifying query correctness.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"explain_query","description":"Run EXPLAIN ANALYZE on a query to get its execution plan. Use for performance analysis and optimization.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query to explain"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"list_databases","description":"List all databases on the server. Use to find which database to connect to.","parameters":{"type":"object","properties":{},"required":[]}}},
  {"type":"function","function":{"name":"list_schemas","description":"List all schemas in the current database, indicating which are user schemas vs system schemas.","parameters":{"type":"object","properties":{},"required":[]}}},
  {"type":"function","function":{"name":"list_tables","description":"List all tables and views in a schema. Returns table names, types, and estimated row counts.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name (defaults to public)","default":"public"}},"required":[]}}},
  {"type":"function","function":{"name":"describe_table","description":"Get detailed structure of a table: columns (name, type, nullable, default, PK), indexes, and constraints.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}}},
  {"type":"function","function":{"name":"open_table","description":"Open a table's data view in the app. Use when the user wants to see/browse a table's data.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}}},
  {"type":"function","function":{"name":"open_table_structure","description":"Open a table's structure view in the app showing columns, indexes, and constraints.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}}},
  {"type":"function","function":{"name":"create_query_tab","description":"Open a new SQL query tab in the editor, optionally pre-filled with SQL.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"SQL to pre-fill in the editor (optional)"},"title":{"type":"string","description":"Tab title (optional)"}},"required":[]}}},
  {"type":"function","function":{"name":"set_editor_sql","description":"Write SQL into the active query tab, replacing whatever is there. Opens a new query tab only if no query tab is active. Use this to put a query in the editor for the user to review. Always prefer this over showing SQL in your text response.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to write into the editor"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"run_sql","description":"Write SQL into the active query tab and execute it immediately, replacing whatever is there. Returns the query results. Reuses the current query tab so multiple run_sql calls iterate in-place rather than opening new tabs. IMPORTANT: For destructive operations (DROP, DELETE, TRUNCATE, ALTER), always warn the user and ask for confirmation first.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to execute"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"switch_tab","description":"Switch to an existing tab by matching its title. Use to navigate between open tabs.","parameters":{"type":"object","properties":{"title":{"type":"string","description":"The tab title (or substring) to switch to"}},"required":["title"]}}},
  {"type":"function","function":{"name":"switch_schema","description":"Change the active schema in the sidebar browser.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name to switch to"}},"required":["schema"]}}},
  {"type":"function","function":{"name":"filter_table","description":"Apply a WHERE clause filter to the currently open table view. Opens the table first if not already open. Use when the user asks to filter, search, or find rows in a table.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"filter":{"type":"string","description":"SQL WHERE clause without the WHERE keyword, e.g. \"status = 'active' AND age > 18\". Pass empty string to clear the filter."}},"required":["table","filter"]}}},
  {"type":"function","function":{"name":"sort_table","description":"Sort the currently open table view by a column. Opens the table first if not already open.","parameters":{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"column":{"type":"string","description":"Column name to sort by"},"direction":{"type":"string","enum":["ASC","DESC"],"description":"Sort direction","default":"ASC"}},"required":["table","column"]}}},
  {"type":"function","function":{"name":"export_csv","description":"Export query results to a CSV file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as CSV.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"export_json","description":"Export query results to a JSON file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as JSON.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"copy_results","description":"Copy current query results to the clipboard as tab-separated text. Use when the user asks to copy results.","parameters":{"type":"object","properties":{},"required":[]}}},
  {"type":"function","function":{"name":"query_chart","description":"Run a SQL query and render the results as a chart inline in the chat. The query is executed server-side and data never passes through you — this is token-efficient for large result sets. Write SQL that returns columns suitable for the chart type (e.g. a label column and one or more numeric columns).","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"SQL query that returns the chart data (label column + numeric columns)"},"chart_type":{"type":"string","enum":["bar","line","area","pie","scatter"],"description":"The type of chart to render"},"title":{"type":"string","description":"Chart title"},"x_key":{"type":"string","description":"Column name from query results for the X axis / labels"},"y_key":{"type":"string","description":"Column name from query results for the primary Y axis values"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"}}},"description":"Optional: multiple Y columns for multi-series charts"}},"required":["sql","chart_type","title","x_key","y_key"]}}}
]"#;

pub const AI_TOOLS_ANTHROPIC: &str = r#"[
  {"name":"run_readonly_query","description":"Execute a read-only SQL query against the connected database. Returns up to 50 rows. Use for sampling data, checking counts, verifying query correctness.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}},
  {"name":"explain_query","description":"Run EXPLAIN ANALYZE on a query to get its execution plan. Use for performance analysis and optimization.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query to explain"}},"required":["sql"]}},
  {"name":"list_databases","description":"List all databases on the server. Use to find which database to connect to.","input_schema":{"type":"object","properties":{},"required":[]}},
  {"name":"list_schemas","description":"List all schemas in the current database, indicating which are user schemas vs system schemas.","input_schema":{"type":"object","properties":{},"required":[]}},
  {"name":"list_tables","description":"List all tables and views in a schema. Returns table names, types, and estimated row counts.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name (defaults to public)","default":"public"}},"required":[]}},
  {"name":"describe_table","description":"Get detailed structure of a table: columns (name, type, nullable, default, PK), indexes, and constraints.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}},
  {"name":"open_table","description":"Open a table's data view in the app. Use when the user wants to see/browse a table's data.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}},
  {"name":"open_table_structure","description":"Open a table's structure view in the app showing columns, indexes, and constraints.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name","default":"public"},"table":{"type":"string","description":"The table name"}},"required":["table"]}},
  {"name":"create_query_tab","description":"Open a new SQL query tab in the editor, optionally pre-filled with SQL.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"SQL to pre-fill in the editor (optional)"},"title":{"type":"string","description":"Tab title (optional)"}},"required":[]}},
  {"name":"set_editor_sql","description":"Write SQL into the active query tab, replacing whatever is there. Opens a new query tab only if no query tab is active. Use this to put a query in the editor for the user to review. Always prefer this over showing SQL in your text response.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to write into the editor"}},"required":["sql"]}},
  {"name":"run_sql","description":"Write SQL into the active query tab and execute it immediately, replacing whatever is there. Returns the query results. Reuses the current query tab so multiple run_sql calls iterate in-place rather than opening new tabs. IMPORTANT: For destructive operations (DROP, DELETE, TRUNCATE, ALTER), always warn the user and ask for confirmation first.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL to execute"}},"required":["sql"]}},
  {"name":"switch_tab","description":"Switch to an existing tab by matching its title. Use to navigate between open tabs.","input_schema":{"type":"object","properties":{"title":{"type":"string","description":"The tab title (or substring) to switch to"}},"required":["title"]}},
  {"name":"switch_schema","description":"Change the active schema in the sidebar browser.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"The schema name to switch to"}},"required":["schema"]}},
  {"name":"filter_table","description":"Apply a WHERE clause filter to the currently open table view. Opens the table first if not already open. Use when the user asks to filter, search, or find rows in a table.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"filter":{"type":"string","description":"SQL WHERE clause without the WHERE keyword, e.g. \"status = 'active' AND age > 18\". Pass empty string to clear the filter."}},"required":["table","filter"]}},
  {"name":"sort_table","description":"Sort the currently open table view by a column. Opens the table first if not already open.","input_schema":{"type":"object","properties":{"schema":{"type":"string","description":"Schema name","default":"public"},"table":{"type":"string","description":"Table name"},"column":{"type":"string","description":"Column name to sort by"},"direction":{"type":"string","enum":["ASC","DESC"],"description":"Sort direction","default":"ASC"}},"required":["table","column"]}},
  {"name":"export_csv","description":"Export query results to a CSV file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as CSV.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}},
  {"name":"export_json","description":"Export query results to a JSON file. Opens a save dialog for the user to choose where to save. Use when the user asks to export, download, or save data as JSON.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SQL query whose results to export"}},"required":["sql"]}},
  {"name":"copy_results","description":"Copy current query results to the clipboard as tab-separated text. Use when the user asks to copy results.","input_schema":{"type":"object","properties":{},"required":[]}},
  {"name":"query_chart","description":"Run a SQL query and render the results as a chart inline in the chat. The query is executed server-side and data never passes through you — this is token-efficient for large result sets. Write SQL that returns columns suitable for the chart type (e.g. a label column and one or more numeric columns).","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"SQL query that returns the chart data (label column + numeric columns)"},"chart_type":{"type":"string","enum":["bar","line","area","pie","scatter"],"description":"The type of chart to render"},"title":{"type":"string","description":"Chart title"},"x_key":{"type":"string","description":"Column name from query results for the X axis / labels"},"y_key":{"type":"string","description":"Column name from query results for the primary Y axis values"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"}}},"description":"Optional: multiple Y columns for multi-series charts"}},"required":["sql","chart_type","title","x_key","y_key"]}}
]"#;

fn openai_tools_to_gemini(openai_json: &str) -> serde_json::Value {
    let tools: Vec<serde_json::Value> = serde_json::from_str(openai_json).unwrap();
    let declarations: Vec<serde_json::Value> = tools
        .into_iter()
        .filter_map(|t| t.get("function").cloned())
        .collect();
    serde_json::json!([{"functionDeclarations": declarations}])
}

fn history_to_gemini_contents(history: &[serde_json::Value]) -> Vec<serde_json::Value> {
    history
        .iter()
        .filter_map(|msg| {
            let role = msg["role"].as_str()?;
            let content = msg["content"].as_str()?;
            let gemini_role = if role == "assistant" { "model" } else { role };
            Some(serde_json::json!({
                "role": gemini_role,
                "parts": [{"text": content}]
            }))
        })
        .collect()
}

/// Public wrapper for MCP server to call into the tool executor.
pub async fn execute_tool_public(
    app: &AppHandle,
    db: &SharedDbManager,
    connection_id: &str,
    tool_name: &str,
    tool_input: &serde_json::Value,
    on_event: &Channel<AiStreamEvent>,
) -> Result<String, String> {
    execute_tool(app, db, connection_id, tool_name, tool_input, on_event).await
}

async fn execute_tool(
    app: &AppHandle,
    db: &SharedDbManager,
    connection_id: &str,
    tool_name: &str,
    tool_input: &serde_json::Value,
    on_event: &Channel<AiStreamEvent>,
) -> Result<String, String> {
    let is_sqlite = {
        let manager = db.lock().await;
        matches!(manager.get_conn(connection_id)?, DbConn::Sqlite(_))
    };

    match tool_name {
        "open_table" | "open_table_structure" | "create_query_tab" | "set_editor_sql"
        | "switch_tab" | "switch_schema" | "copy_results"
        | "filter_table" | "sort_table" => {
            let _ = on_event.send(AiStreamEvent::UiAction {
                action: tool_name.to_string(),
                params: tool_input.to_string(),
            });
            let label = tool_name.replace('_', " ");
            Ok(format!("Done. UI action '{}' dispatched to the app.", label))
        }

        "run_sql" => {
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;
            let _ = on_event.send(AiStreamEvent::UiAction {
                action: "run_sql".to_string(),
                params: tool_input.to_string(),
            });

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let sql_owned = sql.to_string();
                    let result = tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &sql_owned))
                        .await.map_err(|e| e.to_string())?;
                    return match result {
                        Ok(r) => Ok(format!("Query executed in {}ms. {} rows returned.", r.execution_time_ms, r.row_count)),
                        Err(e) => Ok(format!("Query error: {}", e)),
                    };
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let start = std::time::Instant::now();
            let result = client.query(sql, &[]).await;
            let elapsed = start.elapsed().as_millis();
            match result {
                Ok(rows) => {
                    let formatted = format_query_rows(&rows, 50)?;
                    Ok(format!(
                        "Query executed in {}ms. Results:\n{}",
                        elapsed, formatted
                    ))
                }
                Err(e) => Ok(format!("Query error: {}", e)),
            }
        }

        "query_chart" => {
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;
            let chart_type = tool_input["chart_type"].as_str().unwrap_or("bar");
            let title = tool_input["title"].as_str().unwrap_or("Chart");
            let x_key = tool_input["x_key"].as_str().unwrap_or("label");
            let y_key = tool_input["y_key"].as_str().unwrap_or("value");
            let series = tool_input.get("series");

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let sql_owned = sql.to_string();
                    let qr = tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &sql_owned))
                        .await.map_err(|e| e.to_string())??;
                    if qr.rows.is_empty() {
                        return Ok("Query returned 0 rows — nothing to chart.".to_string());
                    }
                    let data: Vec<serde_json::Value> = qr.rows.iter().map(|row| {
                        let mut obj = serde_json::Map::new();
                        for (i, col) in qr.columns.iter().enumerate() {
                            if let Some(ref v) = row[i] {
                                if let Ok(n) = v.parse::<f64>() {
                                    obj.insert(col.name.clone(), serde_json::json!(n));
                                } else {
                                    obj.insert(col.name.clone(), serde_json::Value::String(v.clone()));
                                }
                            } else {
                                obj.insert(col.name.clone(), serde_json::Value::Null);
                            }
                        }
                        serde_json::Value::Object(obj)
                    }).collect();
                    let mut chart_spec = serde_json::json!({
                        "chart_type": chart_type, "title": title,
                        "data": data, "x_key": x_key, "y_key": y_key,
                    });
                    if let Some(s) = series { chart_spec["series"] = s.clone(); }
                    let _ = on_event.send(AiStreamEvent::UiAction {
                        action: "show_chart".to_string(), params: chart_spec.to_string(),
                    });
                    return Ok(format!("Chart rendered with {} data points.", data.len()));
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);

            let rows = client.query(sql, &[]).await.map_err(pg_err_str)?;
            if rows.is_empty() {
                return Ok("Query returned 0 rows — nothing to chart.".to_string());
            }

            let columns: Vec<String> = rows[0].columns().iter().map(|c| c.name().to_string()).collect();
            let data: Vec<serde_json::Value> = rows.iter().map(|row| {
                let mut obj = serde_json::Map::new();
                for (i, col) in columns.iter().enumerate() {
                    let val = extract_cell(row, i, row.columns().get(i).unwrap());
                    if let Some(ref v) = val {
                        if let Ok(n) = v.parse::<f64>() {
                            obj.insert(col.clone(), serde_json::json!(n));
                        } else {
                            obj.insert(col.clone(), serde_json::Value::String(v.clone()));
                        }
                    } else {
                        obj.insert(col.clone(), serde_json::Value::Null);
                    }
                }
                serde_json::Value::Object(obj)
            }).collect();

            let mut chart_spec = serde_json::json!({
                "chart_type": chart_type,
                "title": title,
                "data": data,
                "x_key": x_key,
                "y_key": y_key,
            });
            if let Some(s) = series {
                chart_spec["series"] = s.clone();
            }

            let _ = on_event.send(AiStreamEvent::UiAction {
                action: "show_chart".to_string(),
                params: chart_spec.to_string(),
            });

            Ok(format!("Chart rendered with {} data points.", data.len()))
        }

        "export_csv" | "export_json" => {
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;
            let format = if tool_name == "export_json" { "json" } else { "csv" };

            let (columns, all_rows) = if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let sql_owned = sql.to_string();
                    tokio::task::spawn_blocking(move || crate::sqlite::export_rows(&c, &sql_owned))
                        .await.map_err(|e| e.to_string())??
                } else { unreachable!() }
            } else {
                let manager = db.lock().await;
                let client = manager.get_client(connection_id)?;
                drop(manager);
                let rows = client.query(sql, &[]).await.map_err(pg_err_str)?;
                if rows.is_empty() {
                    return Ok("Query returned 0 rows — nothing to export.".to_string());
                }
                let columns: Vec<String> = rows[0].columns().iter().map(|c| c.name().to_string()).collect();
                let all_rows: Vec<Vec<String>> = rows.iter().map(|row| {
                    row.columns().iter().enumerate()
                        .map(|(i, col)| extract_cell(row, i, col).unwrap_or_default())
                        .collect()
                }).collect();
                (columns, all_rows)
            };

            let (content, ext, filter_name) = if format == "json" {
                let json_rows: Vec<serde_json::Value> = all_rows.iter().map(|row| {
                    let mut obj = serde_json::Map::new();
                    for (i, col) in columns.iter().enumerate() {
                        obj.insert(col.clone(), serde_json::Value::String(row[i].clone()));
                    }
                    serde_json::Value::Object(obj)
                }).collect();
                (serde_json::to_string_pretty(&json_rows).unwrap_or_default(), "json", "JSON")
            } else {
                let mut csv = columns.join(",") + "\n";
                for row in &all_rows {
                    let line: Vec<String> = row.iter().map(|v| {
                        if v.contains(',') || v.contains('"') || v.contains('\n') {
                            format!("\"{}\"", v.replace('"', "\"\""))
                        } else { v.clone() }
                    }).collect();
                    csv.push_str(&line.join(","));
                    csv.push('\n');
                }
                (csv, "csv", "CSV")
            };

            use tauri_plugin_dialog::DialogExt;
            let file_path = app.dialog().file()
                .set_title(&format!("Export as {}", filter_name))
                .add_filter(filter_name, &[ext])
                .set_file_name(&format!("export.{}", ext))
                .blocking_save_file();

            match file_path {
                Some(path) => {
                    std::fs::write(path.as_path().unwrap(), &content).map_err(|e| e.to_string())?;
                    Ok(format!("Exported {} rows as {} ({} bytes)", all_rows.len(), filter_name, content.len()))
                }
                None => Ok("Export cancelled by user".to_string()),
            }
        }

        "list_databases" => {
            if is_sqlite { return Ok("Databases:\n  main\n".to_string()); }
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let rows = client
                .query(
                    "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            let mut out = String::from("Databases:\n");
            for row in &rows {
                let name: String = row.get(0);
                out.push_str(&format!("  {}\n", name));
            }
            Ok(out)
        }

        "list_schemas" => {
            if is_sqlite { return Ok("Schemas:\n  main\n".to_string()); }
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let rows = client
                .query(
                    "SELECT schema_name, \
                     CASE WHEN schema_name IN ('information_schema','pg_catalog','pg_toast') THEN true ELSE false END AS is_system \
                     FROM information_schema.schemata ORDER BY is_system, schema_name",
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            let mut out = String::from("Schemas:\n");
            for row in &rows {
                let name: String = row.get(0);
                let is_system: bool = row.get(1);
                out.push_str(&format!("  {}{}\n", name, if is_system { " (system)" } else { "" }));
            }
            Ok(out)
        }

        "list_tables" => {
            let schema = tool_input["schema"].as_str().unwrap_or("public");

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let tables = tokio::task::spawn_blocking(move || crate::sqlite::get_tables(&c, "main"))
                        .await.map_err(|e| e.to_string())??;
                    let mut out = String::from("Tables:\n");
                    for t in &tables {
                        out.push_str(&format!("  {} ({}, ~{} rows)\n", t.name,
                            if t.table_type == "VIEW" { "view" } else { "table" },
                            t.row_count_estimate.unwrap_or(0)));
                    }
                    if tables.is_empty() { out.push_str("  (none)\n"); }
                    return Ok(out);
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let sql = format!(
                "SELECT c.relname AS name, \
                 CASE c.relkind WHEN 'r' THEN 'table' WHEN 'v' THEN 'view' WHEN 'm' THEN 'materialized view' ELSE c.relkind::text END AS type, \
                 c.reltuples::bigint AS estimated_rows \
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = '{}' AND c.relkind IN ('r','v','m') \
                 ORDER BY c.relname",
                schema.replace('\'', "''")
            );
            let rows = client.query(&sql, &[]).await.map_err(pg_err_str)?;
            let mut out = String::from("Tables in schema:\n");
            for row in &rows {
                let name: String = row.get(0);
                let kind: String = row.get(1);
                let est: i64 = row.get(2);
                out.push_str(&format!("  {} ({}, ~{} rows)\n", name, kind, est));
            }
            if rows.is_empty() {
                out.push_str("  (none)\n");
            }
            Ok(out)
        }

        "describe_table" => {
            let schema = tool_input["schema"].as_str().unwrap_or("public");
            let table = tool_input["table"]
                .as_str()
                .ok_or("Missing table parameter")?;

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let table_owned = table.to_string();
                    let ctx = tokio::task::spawn_blocking(move || crate::sqlite::get_focused_schema_context(&c, "main", &table_owned))
                        .await.map_err(|e| e.to_string())??;
                    return Ok(ctx);
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);

            let col_sql = format!(
                "SELECT c.column_name, c.data_type, c.is_nullable, c.column_default, \
                 CASE WHEN pk.column_name IS NOT NULL THEN true ELSE false END AS is_pk \
                 FROM information_schema.columns c \
                 LEFT JOIN ( \
                   SELECT kcu.column_name FROM information_schema.table_constraints tc \
                   JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema \
                   WHERE tc.constraint_type = 'PRIMARY KEY' AND tc.table_schema = '{schema}' AND tc.table_name = '{table}' \
                 ) pk ON pk.column_name = c.column_name \
                 WHERE c.table_schema = '{schema}' AND c.table_name = '{table}' \
                 ORDER BY c.ordinal_position",
                schema = schema.replace('\'', "''"),
                table = table.replace('\'', "''")
            );
            let col_rows = client.query(&col_sql, &[]).await.map_err(pg_err_str)?;

            let mut out = format!("Table {}.{}:\n\nColumns:\n", schema, table);
            for row in &col_rows {
                let name: String = row.get(0);
                let dtype: String = row.get(1);
                let nullable: String = row.get(2);
                let default: Option<String> = row.get(3);
                let is_pk: bool = row.get(4);
                out.push_str(&format!(
                    "  {} {} {}{}{}\n",
                    name,
                    dtype,
                    if nullable == "YES" { "NULL" } else { "NOT NULL" },
                    if is_pk { " PK" } else { "" },
                    default
                        .map(|d| format!(" DEFAULT {}", d))
                        .unwrap_or_default()
                ));
            }

            let idx_sql = format!(
                "SELECT indexname, indexdef FROM pg_indexes WHERE schemaname = '{}' AND tablename = '{}'",
                schema.replace('\'', "''"),
                table.replace('\'', "''")
            );
            if let Ok(idx_rows) = client.query(&idx_sql, &[]).await {
                if !idx_rows.is_empty() {
                    out.push_str("\nIndexes:\n");
                    for row in &idx_rows {
                        let name: String = row.get(0);
                        let def: String = row.get(1);
                        out.push_str(&format!("  {} — {}\n", name, def));
                    }
                }
            }

            let fk_sql = format!(
                "SELECT conname, pg_get_constraintdef(oid) FROM pg_constraint \
                 WHERE conrelid = '{schema}.{table}'::regclass AND contype = 'f'",
                schema = schema.replace('\'', "''"),
                table = table.replace('\'', "''")
            );
            if let Ok(fk_rows) = client.query(&fk_sql, &[]).await {
                if !fk_rows.is_empty() {
                    out.push_str("\nForeign keys:\n");
                    for row in &fk_rows {
                        let name: String = row.get(0);
                        let def: String = row.get(1);
                        out.push_str(&format!("  {} — {}\n", name, def));
                    }
                }
            }

            Ok(out)
        }

        "run_readonly_query" => {
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let sql_owned = sql.to_string();
                    let result = tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &sql_owned))
                        .await.map_err(|e| e.to_string())?;
                    return match result {
                        Ok(qr) => {
                            let mut out = String::new();
                            if !qr.columns.is_empty() {
                                out.push_str(&qr.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" | "));
                                out.push('\n');
                            }
                            for row in qr.rows.iter().take(50) {
                                out.push_str(&row.iter().map(|v| v.as_deref().unwrap_or("NULL")).collect::<Vec<_>>().join(" | "));
                                out.push('\n');
                            }
                            if qr.row_count > 50 { out.push_str(&format!("... ({} total rows)\n", qr.row_count)); }
                            Ok(out)
                        }
                        Err(e) => Ok(format!("Query error: {}", e)),
                    };
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let result = client
                .query(
                    &format!("SET LOCAL statement_timeout = '5s'; {}", sql),
                    &[],
                )
                .await;
            match result {
                Err(_) => {
                    client.execute("BEGIN READ ONLY", &[]).await.map_err(pg_err_str)?;
                    client.execute("SET LOCAL statement_timeout = '5s'", &[]).await.ok();
                    let rows_result = client.query(sql, &[]).await;
                    client.execute("ROLLBACK", &[]).await.ok();
                    match rows_result {
                        Ok(rows) => format_query_rows(&rows, 50),
                        Err(e) => Ok(format!("Query error: {}", e)),
                    }
                }
                Ok(rows) => format_query_rows(&rows, 50),
            }
        }

        "explain_query" => {
            if is_sqlite {
                let sql = tool_input["sql"].as_str().ok_or("Missing sql parameter")?;
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let explain_sql = format!("EXPLAIN QUERY PLAN {}", sql);
                    let result = tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &explain_sql))
                        .await.map_err(|e| e.to_string())?;
                    return match result {
                        Ok(qr) => {
                            let mut out = String::from("EXPLAIN QUERY PLAN:\n");
                            for row in &qr.rows {
                                out.push_str(&row.iter().map(|v| v.as_deref().unwrap_or("")).collect::<Vec<_>>().join(" | "));
                                out.push('\n');
                            }
                            Ok(out)
                        }
                        Err(e) => Ok(format!("Explain error: {}", e)),
                    };
                }
            }
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            client.execute("BEGIN READ ONLY", &[]).await.map_err(pg_err_str)?;
            client.execute("SET LOCAL statement_timeout = '10s'", &[]).await.ok();
            let explain_sql = format!("EXPLAIN (ANALYZE, COSTS, BUFFERS, FORMAT TEXT) {}", sql);
            let result = client.query(&explain_sql, &[]).await;
            client.execute("ROLLBACK", &[]).await.ok();
            match result {
                Ok(rows) => {
                    let lines: Vec<String> = rows
                        .iter()
                        .filter_map(|r| r.try_get::<_, String>(0).ok())
                        .collect();
                    Ok(lines.join("\n"))
                }
                Err(e) => Ok(format!("EXPLAIN error: {}", e)),
            }
        }

        _ => Err(format!("Unknown tool: {}", tool_name)),
    }
}

pub fn truncate_utf8_public(s: &str, max_bytes: usize) -> String {
    truncate_utf8(s, max_bytes)
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

fn format_query_rows(rows: &[tokio_postgres::Row], limit: usize) -> Result<String, String> {
    if rows.is_empty() {
        return Ok("(0 rows)".to_string());
    }
    let cols: Vec<String> = rows[0]
        .columns()
        .iter()
        .map(|c| c.name().to_string())
        .collect();
    let mut out = cols.join(" | ") + "\n";
    for row in rows.iter().take(limit) {
        let vals: Vec<String> = row
            .columns()
            .iter()
            .enumerate()
            .map(|(i, col)| extract_cell(row, i, col).unwrap_or_else(|| "NULL".to_string()))
            .collect();
        out.push_str(&vals.join(" | "));
        out.push('\n');
    }
    if rows.len() > limit {
        out.push_str(&format!("... ({} total rows)\n", rows.len()));
    }
    Ok(out)
}

#[tauri::command]
pub async fn ai_assist_stream(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    on_event: Channel<AiStreamEvent>,
    request: AiRequest,
) -> Result<(), String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    // Build a lightweight schema context: just table names for orientation.
    // The AI uses list_tables / describe_table tools to discover column details.
    // If the user is viewing a specific table, include focused detail for that table + FK neighbors.
    let mut request = request;
    if let Some(ref conn_id) = request.connection_id.clone() {
        let active_schema = request.active_schema.clone().unwrap_or_else(|| "public".to_string());
        let active_table = request.active_table.clone();
        if let Ok(ctx) = async {
            let manager = db.lock().await;
            let conn = manager.get_conn(conn_id)?;
            drop(manager);
            match conn {
                DbConn::Sqlite(c) => {
                    let s = active_schema.clone();
                    let t = active_table.clone();
                    tokio::task::spawn_blocking(move || {
                        let listing = crate::sqlite::get_table_listing(&c, &s)?;
                        let focused = if let Some(ref tbl) = t {
                            crate::sqlite::get_focused_schema_context(&c, &s, tbl).ok()
                        } else { None };
                        Ok::<_, String>(build_lightweight_context(&listing, focused.as_deref()))
                    }).await.map_err(|e| e.to_string())?
                }
                DbConn::Postgres(client) => {
                    let listing = get_table_listing(&client, &active_schema).await?;
                    let focused = if let Some(ref tbl) = active_table {
                        get_focused_schema_context(&client, &active_schema, tbl).await.ok()
                    } else { None };
                    Ok(build_lightweight_context(&listing, focused.as_deref()))
                }
            }
        }.await {
            request.schema_context = ctx;
        }
    }

    let (system_prompt, user_message) = build_ai_prompts(&request);
    let mut full_content = String::new();
    let has_db = request.connection_id.is_some();
    let conn_id = request.connection_id.clone().unwrap_or_default();
    let session_id = request.session_id.clone().unwrap_or_default();
    let model_id = request.model.clone().unwrap_or_default();

    // Load thread history from DB and persist the new user message
    let app_db: State<'_, AppDb> = app.state();
    let db_messages = if !session_id.is_empty() {
        app_db.load_thread_messages(&session_id).unwrap_or_default()
    } else {
        Vec::new()
    };
    let msg_idx = db_messages.last().map_or(0, |m| m.idx + 1);

    if !session_id.is_empty() {
        persist_llm_message(
            &app_db, &session_id, msg_idx, "user", &model_id,
            &[("text".to_string(), serde_json::json!({"text": &request.prompt}))],
        );
    }

    // Convert history to provider-native format
    let history: Vec<serde_json::Value> = match request.provider.as_str() {
        "anthropic" => history_to_anthropic(&db_messages),
        "gemini" => history_to_gemini(&db_messages),
        _ => history_to_openai(&db_messages),
    };

    log::info!("[AI] Starting stream: provider={}, has_db={}, history_len={}", request.provider, has_db, history.len());

    let result: Result<(), String> = match request.provider.as_str() {
        "anthropic" => {
            let model = request
                .model
                .unwrap_or_else(|| "claude-sonnet-5".to_string());
            let mut messages = history.clone();
            messages.push(serde_json::json!({"role": "user", "content": user_message}));

            if has_db {
                let tools: serde_json::Value = serde_json::from_str(AI_TOOLS_ANTHROPIC).unwrap();
                let max_tool_rounds = 50;
                for round in 0..max_tool_rounds {
                    log::info!("[AI] Anthropic tool round {}/{} (model={})", round + 1, max_tool_rounds, model);
                    let body = serde_json::json!({
                        "model": model,
                        "max_tokens": 4096,
                        "stream": true,
                        "system": system_prompt,
                        "tools": tools,
                        "messages": messages
                    });
                    let mut resp = http
                        .post("https://api.anthropic.com/v1/messages")
                        .header("x-api-key", &request.api_key)
                        .header("anthropic-version", "2023-06-01")
                        .header("content-type", "application/json")
                        .json(&body)
                        .send()
                        .await
                        .map_err(|e| {
                            log::error!("[AI] Anthropic request failed: {}", e);
                            format!("Request failed: {}", e)
                        })?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        log::error!("[AI] Anthropic API error ({}): {}", status, text);
                        return Err(format!("Anthropic API error: {}", text));
                    }

                    let mut stop_reason = String::new();
                    let mut assistant_content: Vec<serde_json::Value> = Vec::new();
                    let mut has_tool_use = false;
                    let mut tool_results: Vec<serde_json::Value> = Vec::new();

                    // Track current content blocks being streamed
                    let mut current_block_type = String::new();
                    let mut current_text = String::new();
                    let mut current_tool_name = String::new();
                    let mut current_tool_id = String::new();
                    let mut current_tool_input = String::new();
                    let mut current_thinking = String::new();
                    let mut current_signature = String::new();

                    let mut buf = String::new();
                    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].to_string();
                            buf = buf[pos + 1..].to_string();
                            let line = line.trim();
                            if line.is_empty() || !line.starts_with("data: ") { continue; }
                            let data = &line[6..];
                            if data == "[DONE]" { continue; }
                            let Ok(json) = serde_json::from_str::<serde_json::Value>(data) else { continue };
                            let event_type = json["type"].as_str().unwrap_or("");

                            match event_type {
                                "content_block_start" => {
                                    let block = &json["content_block"];
                                    current_block_type = block["type"].as_str().unwrap_or("").to_string();
                                    match current_block_type.as_str() {
                                        "text" => { current_text.clear(); }
                                        "tool_use" => {
                                            current_tool_name = block["name"].as_str().unwrap_or("").to_string();
                                            current_tool_id = block["id"].as_str().unwrap_or("").to_string();
                                            current_tool_input.clear();
                                        }
                                        "thinking" => {
                                            current_thinking.clear();
                                            current_signature.clear();
                                            let _ = on_event.send(AiStreamEvent::Thinking);
                                        }
                                        _ => {}
                                    }
                                }
                                "content_block_delta" => {
                                    let delta = &json["delta"];
                                    let delta_type = delta["type"].as_str().unwrap_or("");
                                    match delta_type {
                                        "text_delta" => {
                                            if let Some(t) = delta["text"].as_str() {
                                                current_text.push_str(t);
                                                full_content.push_str(t);
                                                let _ = on_event.send(AiStreamEvent::Delta { content: t.to_string() });
                                            }
                                        }
                                        "input_json_delta" => {
                                            if let Some(p) = delta["partial_json"].as_str() {
                                                current_tool_input.push_str(p);
                                            }
                                        }
                                        "thinking_delta" => {
                                            if let Some(t) = delta["thinking"].as_str() {
                                                current_thinking.push_str(t);
                                            }
                                        }
                                        "signature_delta" => {
                                            if let Some(s) = delta["signature"].as_str() {
                                                current_signature.push_str(s);
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                "content_block_stop" => {
                                    if current_block_type == "thinking" {
                                        if !current_thinking.is_empty() {
                                            assistant_content.push(serde_json::json!({
                                                "type": "thinking",
                                                "thinking": current_thinking,
                                                "signature": current_signature
                                            }));
                                        }
                                    } else if current_block_type == "text" {
                                        assistant_content.push(serde_json::json!({
                                            "type": "text",
                                            "text": current_text
                                        }));
                                    } else if current_block_type == "tool_use" {
                                        has_tool_use = true;
                                        let tool_input: serde_json::Value = serde_json::from_str(&current_tool_input)
                                            .unwrap_or_else(|e| {
                                                log::warn!("[AI] Failed to parse tool input for '{}': {} (raw: '{}')", current_tool_name, e, current_tool_input);
                                                serde_json::json!({})
                                            });
                                        let input_str = current_tool_input.clone();

                                        log::info!("[AI] Tool call: {} (id={})", current_tool_name, current_tool_id);
                                        log::debug!("[AI] Tool input: {}", input_str);

                                        assistant_content.push(serde_json::json!({
                                            "type": "tool_use",
                                            "id": current_tool_id,
                                            "name": current_tool_name,
                                            "input": tool_input
                                        }));

                                        let _ = on_event.send(AiStreamEvent::ToolCall {
                                            name: current_tool_name.clone(),
                                            input: input_str,
                                        });

                                        let tool_start = std::time::Instant::now();
                                        let tool_result = execute_tool(&app, &db, &conn_id, &current_tool_name, &tool_input, &on_event).await;
                                        let tool_elapsed = tool_start.elapsed().as_millis();
                                        let result_text = tool_result.unwrap_or_else(|e| {
                                            log::error!("[AI] Tool '{}' failed after {}ms: {}", current_tool_name, tool_elapsed, e);
                                            format!("Error: {}", e)
                                        });
                                        log::info!("[AI] Tool '{}' completed in {}ms (result: {} bytes)", current_tool_name, tool_elapsed, result_text.len());
                                        let summary = truncate_utf8(&result_text, 200);

                                        let _ = on_event.send(AiStreamEvent::ToolResult {
                                            name: current_tool_name.clone(),
                                            summary,
                                        });

                                        tool_results.push(serde_json::json!({
                                            "type": "tool_result",
                                            "tool_use_id": current_tool_id,
                                            "content": result_text
                                        }));
                                    }
                                }
                                "message_delta" => {
                                    if let Some(sr) = json["delta"]["stop_reason"].as_str() {
                                        stop_reason = sr.to_string();
                                    }
                                }
                                _ => {}
                            }
                        }
                    }

                    messages.push(serde_json::json!({"role": "assistant", "content": assistant_content}));

                    // Persist assistant message content blocks (every round, including the final one)
                    let persisted_assistant = if !session_id.is_empty() {
                        let assist_idx = msg_idx + 1 + (round as i64 * 2);
                        let mut blocks: Vec<(String, serde_json::Value)> = Vec::new();
                        for ac in &assistant_content {
                            let ctype = ac["type"].as_str().unwrap_or("text");
                            match ctype {
                                "text" => blocks.push(("text".to_string(), serde_json::json!({"text": ac["text"]}))),
                                "thinking" => blocks.push(("thinking".to_string(), serde_json::json!({"thinking": ac["thinking"], "signature": ac["signature"]}))),
                                "tool_use" => blocks.push(("tool_use".to_string(), serde_json::json!({"id": ac["id"], "name": ac["name"], "input": ac["input"]}))),
                                _ => {}
                            }
                        }
                        if !blocks.is_empty() {
                            persist_llm_message(&app_db, &session_id, assist_idx, "assistant", &model_id, &blocks);
                            true
                        } else { false }
                    } else { false };

                    // Persist tool results whenever tools were used
                    if !tool_results.is_empty() && !session_id.is_empty() {
                        let tr_idx = msg_idx + 2 + (round as i64 * 2);
                        let blocks: Vec<(String, serde_json::Value)> = tool_results.iter().map(|tr| {
                            ("tool_result".to_string(), serde_json::json!({
                                "toolUseId": tr["tool_use_id"],
                                "content": tr["content"],
                                "isError": false
                            }))
                        }).collect();
                        persist_llm_message(&app_db, &session_id, tr_idx, "user", "", &blocks);
                    }

                    if has_tool_use && stop_reason == "tool_use" {
                        if round + 1 >= max_tool_rounds {
                            log::warn!("[AI] Anthropic hit tool round limit ({})", max_tool_rounds);
                            let _ = on_event.send(AiStreamEvent::ToolLimitReached { rounds: max_tool_rounds });
                            break;
                        }
                        log::info!("[AI] Anthropic stop_reason=tool_use, continuing to next round ({} tool results)", tool_results.len());
                        messages.push(serde_json::json!({"role": "user", "content": tool_results}));
                        let _ = on_event.send(AiStreamEvent::Thinking);
                    } else {
                        log::info!("[AI] Anthropic stream complete (stop_reason={})", stop_reason);
                        break;
                    }
                }
                Ok(())
            } else {
                let body = serde_json::json!({
                    "model": model,
                    "max_tokens": 4096,
                    "stream": true,
                    "system": system_prompt,
                    "messages": messages
                });
                let mut resp = http
                    .post("https://api.anthropic.com/v1/messages")
                    .header("x-api-key", &request.api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Anthropic API error: {}", text));
                }
                stream_sse(&mut resp, &on_event, &mut full_content, |json| {
                    if json["type"] == "content_block_delta" { json["delta"]["text"].as_str() } else { None }
                }).await
            }
        }
        "gemini" => {
            let model = request
                .model
                .unwrap_or_else(|| "gemini-2.5-flash".to_string());
            let api_key = &request.api_key;
            let mut contents = history_to_gemini_contents(&history);
            contents.push(serde_json::json!({
                "role": "user",
                "parts": [{"text": user_message}]
            }));

            if has_db {
                let tools = openai_tools_to_gemini(AI_TOOLS_OPENAI);
                let max_tool_rounds = 50;

                for round in 0..max_tool_rounds {
                    log::info!("[AI] Gemini tool round {}/{} (model={})", round + 1, max_tool_rounds, model);
                    let body = serde_json::json!({
                        "contents": contents,
                        "systemInstruction": {"parts": [{"text": system_prompt}]},
                        "tools": tools,
                        "generationConfig": {
                            "temperature": 0.3,
                            "maxOutputTokens": 8192
                        }
                    });
                    let url = format!(
                        "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
                        model, api_key
                    );
                    let mut resp = http
                        .post(&url)
                        .json(&body)
                        .send()
                        .await
                        .map_err(|e| {
                            log::error!("[AI] Gemini request failed: {}", e);
                            format!("Request failed: {}", e)
                        })?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        log::error!("[AI] Gemini API error ({}): {}", status, text);
                        return Err(format!("Gemini API error: {}", text));
                    }

                    let mut round_text = String::new();
                    let mut function_calls: Vec<(String, serde_json::Value)> = Vec::new();

                    let mut buf = String::new();
                    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].to_string();
                            buf = buf[pos + 1..].to_string();
                            let line = line.trim();
                            if line.is_empty() || !line.starts_with("data: ") { continue; }
                            let data = &line[6..];
                            if data == "[DONE]" { continue; }
                            let Ok(json) = serde_json::from_str::<serde_json::Value>(data) else { continue };

                            if let Some(error) = json.get("error") {
                                log::error!("[AI] Gemini stream error: {}", error);
                                return Err(format!("Gemini API error: {}", error["message"].as_str().unwrap_or("Unknown error")));
                            }

                            if let Some(parts) = json["candidates"][0]["content"]["parts"].as_array() {
                                for part in parts {
                                    if let Some(text) = part["text"].as_str() {
                                        if !text.is_empty() {
                                            round_text.push_str(text);
                                            full_content.push_str(text);
                                            let _ = on_event.send(AiStreamEvent::Delta { content: text.to_string() });
                                        }
                                    }
                                    if let Some(fc) = part.get("functionCall") {
                                        let name = fc["name"].as_str().unwrap_or("").to_string();
                                        let args = fc["args"].clone();
                                        function_calls.push((name, args));
                                    }
                                }
                            }
                        }
                    }

                    let mut model_parts: Vec<serde_json::Value> = Vec::new();
                    if !round_text.is_empty() {
                        model_parts.push(serde_json::json!({"text": round_text}));
                    }
                    for (name, args) in &function_calls {
                        model_parts.push(serde_json::json!({"functionCall": {"name": name, "args": args}}));
                    }
                    contents.push(serde_json::json!({"role": "model", "parts": model_parts}));

                    if function_calls.is_empty() {
                        log::info!("[AI] Gemini stream complete (no tool calls, round {})", round + 1);
                        break;
                    }

                    let mut response_parts: Vec<serde_json::Value> = Vec::new();
                    for (name, args) in &function_calls {
                        let input_str = serde_json::to_string(args).unwrap_or_default();
                        log::info!("[AI] Tool call: {} (round {})", name, round + 1);
                        log::debug!("[AI] Tool input: {}", input_str);

                        let _ = on_event.send(AiStreamEvent::ToolCall {
                            name: name.clone(),
                            input: input_str,
                        });

                        let tool_start = std::time::Instant::now();
                        let tool_result = execute_tool(&app, &db, &conn_id, name, args, &on_event).await;
                        let tool_elapsed = tool_start.elapsed().as_millis();
                        let result_text = tool_result.unwrap_or_else(|e| {
                            log::error!("[AI] Tool '{}' failed after {}ms: {}", name, tool_elapsed, e);
                            format!("Error: {}", e)
                        });
                        log::info!("[AI] Tool '{}' completed in {}ms (result: {} bytes)", name, tool_elapsed, result_text.len());
                        let summary = truncate_utf8(&result_text, 200);

                        let _ = on_event.send(AiStreamEvent::ToolResult {
                            name: name.clone(),
                            summary,
                        });

                        response_parts.push(serde_json::json!({
                            "functionResponse": {
                                "name": name,
                                "response": {"content": result_text}
                            }
                        }));
                    }

                    contents.push(serde_json::json!({"role": "user", "parts": response_parts}));

                    if round + 1 >= max_tool_rounds {
                        log::warn!("[AI] Gemini hit tool round limit ({})", max_tool_rounds);
                        let _ = on_event.send(AiStreamEvent::ToolLimitReached { rounds: max_tool_rounds });
                        break;
                    }
                    log::info!("[AI] Gemini continuing to next tool round ({} tool results)", function_calls.len());
                    let _ = on_event.send(AiStreamEvent::Thinking);
                }
                Ok(())
            } else {
                let body = serde_json::json!({
                    "contents": contents,
                    "systemInstruction": {"parts": [{"text": system_prompt}]},
                    "generationConfig": {
                        "temperature": 0.3,
                        "maxOutputTokens": 8192
                    }
                });
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
                    model, api_key
                );
                let mut resp = http
                    .post(&url)
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Gemini API error: {}", text));
                }
                stream_sse(&mut resp, &on_event, &mut full_content, |json| {
                    json["candidates"][0]["content"]["parts"][0]["text"].as_str()
                }).await
            }
        }
        "ollama" => {
            let base = request
                .base_url
                .unwrap_or_else(|| "http://localhost:11434".to_string());
            let model = request
                .model
                .unwrap_or_else(|| "llama3".to_string());
            let mut messages = vec![serde_json::json!({"role": "system", "content": system_prompt})];
            messages.extend(history);
            messages.push(serde_json::json!({"role": "user", "content": user_message}));

            if has_db {
                let tools: serde_json::Value = serde_json::from_str(AI_TOOLS_OPENAI).unwrap();
                let max_tool_rounds = 50;

                for round in 0..max_tool_rounds {
                    log::info!("[AI] Ollama tool round {}/{} (model={})", round + 1, max_tool_rounds, model);
                    let body = serde_json::json!({
                        "model": model,
                        "stream": true,
                        "messages": messages,
                        "tools": tools,
                        "options": { "temperature": 0.3 }
                    });
                    let mut resp = http
                        .post(format!("{}/api/chat", base))
                        .json(&body)
                        .send()
                        .await
                        .map_err(|e| {
                            log::error!("[AI] Ollama request failed: {}", e);
                            format!("Request failed: {}", e)
                        })?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        log::error!("[AI] Ollama API error ({}): {}", status, text);
                        return Err(format!("Ollama API error: {}", text));
                    }

                    let mut round_content = String::new();
                    let mut tool_calls: Vec<serde_json::Value> = Vec::new();

                    let mut buf = String::new();
                    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].to_string();
                            buf = buf[pos + 1..].to_string();
                            if line.trim().is_empty() { continue; }
                            let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) else { continue };

                            if let Some(text) = json["message"]["content"].as_str() {
                                if !text.is_empty() {
                                    round_content.push_str(text);
                                    full_content.push_str(text);
                                    let _ = on_event.send(AiStreamEvent::Delta { content: text.to_string() });
                                }
                            }
                            if let Some(tcs) = json["message"]["tool_calls"].as_array() {
                                tool_calls.extend(tcs.iter().cloned());
                            }
                        }
                    }

                    let mut msg_obj = serde_json::json!({"role": "assistant", "content": round_content});
                    if !tool_calls.is_empty() {
                        msg_obj["tool_calls"] = serde_json::Value::Array(tool_calls.clone());
                    }
                    messages.push(msg_obj);

                    if !tool_calls.is_empty() {
                        log::info!("[AI] Ollama returned {} tool call(s), executing", tool_calls.len());
                        for tc in &tool_calls {
                            let tool_name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                            let tool_args = &tc["function"]["arguments"];
                            let args_str = serde_json::to_string(tool_args).unwrap_or_default();

                            log::info!("[AI] Tool call: {}", tool_name);
                            log::debug!("[AI] Tool input: {}", args_str);

                            let _ = on_event.send(AiStreamEvent::ToolCall {
                                name: tool_name.clone(),
                                input: args_str.clone(),
                            });

                            let tool_start = std::time::Instant::now();
                            let tool_result = execute_tool(&app, &db, &conn_id, &tool_name, tool_args, &on_event).await;
                            let tool_elapsed = tool_start.elapsed().as_millis();
                            let result_text = tool_result.unwrap_or_else(|e| {
                                log::error!("[AI] Tool '{}' failed after {}ms: {}", tool_name, tool_elapsed, e);
                                format!("Error: {}", e)
                            });
                            log::info!("[AI] Tool '{}' completed in {}ms (result: {} bytes)", tool_name, tool_elapsed, result_text.len());
                            let summary = truncate_utf8(&result_text, 200);

                            let _ = on_event.send(AiStreamEvent::ToolResult {
                                name: tool_name.clone(),
                                summary,
                            });

                            messages.push(serde_json::json!({
                                "role": "tool",
                                "content": result_text
                            }));
                        }
                        if round + 1 >= max_tool_rounds {
                            log::warn!("[AI] Ollama hit tool round limit ({})", max_tool_rounds);
                            let _ = on_event.send(AiStreamEvent::ToolLimitReached { rounds: max_tool_rounds });
                            break;
                        }
                        let _ = on_event.send(AiStreamEvent::Thinking);
                    } else {
                        log::info!("[AI] Ollama stream complete (no more tool calls)");
                        break;
                    }
                }
                Ok(())
            } else {
                let body = serde_json::json!({
                    "model": model,
                    "stream": true,
                    "messages": messages
                });
                let mut resp = http
                    .post(format!("{}/api/chat", base))
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;

                let mut buf = String::new();
                while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                    buf.push_str(&String::from_utf8_lossy(&chunk));
                    while let Some(pos) = buf.find('\n') {
                        let line = buf[..pos].to_string();
                        buf = buf[pos + 1..].to_string();
                        if line.trim().is_empty() { continue; }
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&line) {
                            if let Some(text) = json["message"]["content"].as_str() {
                                if !text.is_empty() {
                                    full_content.push_str(text);
                                    let _ = on_event.send(AiStreamEvent::Delta { content: text.to_string() });
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
        }
        "claude-cli" => {
            run_claude_cli(
                &app,
                &db,
                &on_event,
                &conn_id,
                &system_prompt,
                &user_message,
                &db_messages,
                &mut full_content,
                has_db,
                request.model.as_deref(),
                &session_id,
                &model_id,
            )
            .await
        }
        _ => {
            let base = request
                .base_url
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
            let model = request
                .model
                .unwrap_or_else(|| "gpt-4o".to_string());
            let mut messages = vec![serde_json::json!({"role": "system", "content": system_prompt})];
            messages.extend(history);
            messages.push(serde_json::json!({"role": "user", "content": user_message}));

            if has_db {
                let tools: serde_json::Value = serde_json::from_str(AI_TOOLS_OPENAI).unwrap();
                let max_tool_rounds = 50;
                for round in 0..max_tool_rounds {
                    log::info!("[AI] OpenAI tool round {}/{} (model={})", round + 1, max_tool_rounds, model);
                    let body = serde_json::json!({
                        "model": model,
                        "stream": true,
                        "messages": messages,
                        "tools": tools,
                        "temperature": 0.3
                    });
                    let mut resp = http
                        .post(format!("{}/chat/completions", base))
                        .header("Authorization", format!("Bearer {}", request.api_key))
                        .json(&body)
                        .send()
                        .await
                        .map_err(|e| {
                            log::error!("[AI] OpenAI request failed: {}", e);
                            format!("Request failed: {}", e)
                        })?;
                    if !resp.status().is_success() {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        log::error!("[AI] OpenAI API error ({}): {}", status, text);
                        return Err(format!("OpenAI API error: {}", text));
                    }

                    let mut round_content = String::new();
                    let mut finish_reason = String::new();
                    // tool_calls accumulated from streaming deltas: id -> (name, arguments)
                    let mut streamed_tool_calls: Vec<(String, String, String)> = Vec::new();

                    let mut buf = String::new();
                    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].to_string();
                            buf = buf[pos + 1..].to_string();
                            let line = line.trim();
                            if line.is_empty() || !line.starts_with("data: ") { continue; }
                            let data = &line[6..];
                            if data == "[DONE]" { continue; }
                            let Ok(json) = serde_json::from_str::<serde_json::Value>(data) else { continue };

                            let choice = &json["choices"][0];
                            if let Some(fr) = choice["finish_reason"].as_str() {
                                finish_reason = fr.to_string();
                            }
                            let delta = &choice["delta"];
                            if let Some(t) = delta["content"].as_str() {
                                if !t.is_empty() {
                                    round_content.push_str(t);
                                    full_content.push_str(t);
                                    let _ = on_event.send(AiStreamEvent::Delta { content: t.to_string() });
                                }
                            }
                            if let Some(tcs) = delta["tool_calls"].as_array() {
                                for tc in tcs {
                                    let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                                    while streamed_tool_calls.len() <= idx {
                                        streamed_tool_calls.push((String::new(), String::new(), String::new()));
                                    }
                                    if let Some(id) = tc["id"].as_str() {
                                        streamed_tool_calls[idx].0 = id.to_string();
                                    }
                                    if let Some(name) = tc["function"]["name"].as_str() {
                                        streamed_tool_calls[idx].1.push_str(name);
                                    }
                                    if let Some(args) = tc["function"]["arguments"].as_str() {
                                        streamed_tool_calls[idx].2.push_str(args);
                                    }
                                }
                            }
                        }
                    }

                    // Build the full message for conversation history
                    let mut msg_obj = serde_json::json!({"role": "assistant"});
                    if !round_content.is_empty() {
                        msg_obj["content"] = serde_json::Value::String(round_content);
                    }
                    if !streamed_tool_calls.is_empty() {
                        let tc_arr: Vec<serde_json::Value> = streamed_tool_calls.iter().map(|(id, name, args)| {
                            serde_json::json!({
                                "id": id,
                                "type": "function",
                                "function": { "name": name, "arguments": args }
                            })
                        }).collect();
                        msg_obj["tool_calls"] = serde_json::Value::Array(tc_arr);
                    }
                    messages.push(msg_obj);

                    if finish_reason == "tool_calls" && !streamed_tool_calls.is_empty() {
                        log::info!("[AI] OpenAI finish_reason=tool_calls, executing {} tools", streamed_tool_calls.len());
                        for (tool_call_id, tool_name, args_str) in &streamed_tool_calls {
                            log::info!("[AI] Tool call: {} (id={})", tool_name, tool_call_id);
                            log::debug!("[AI] Tool input: {}", args_str);

                            let _ = on_event.send(AiStreamEvent::ToolCall {
                                name: tool_name.clone(),
                                input: args_str.clone(),
                            });

                            let tool_input: serde_json::Value = serde_json::from_str(args_str)
                                .unwrap_or_else(|e| {
                                    log::warn!("[AI] Failed to parse tool input for '{}': {} (raw: '{}')", tool_name, e, args_str);
                                    serde_json::json!({})
                                });
                            let tool_start = std::time::Instant::now();
                            let tool_result = execute_tool(&app, &db, &conn_id, tool_name, &tool_input, &on_event).await;
                            let tool_elapsed = tool_start.elapsed().as_millis();
                            let result_text = tool_result.unwrap_or_else(|e| {
                                log::error!("[AI] Tool '{}' failed after {}ms: {}", tool_name, tool_elapsed, e);
                                format!("Error: {}", e)
                            });
                            log::info!("[AI] Tool '{}' completed in {}ms (result: {} bytes)", tool_name, tool_elapsed, result_text.len());
                            let summary = truncate_utf8(&result_text, 200);

                            let _ = on_event.send(AiStreamEvent::ToolResult {
                                name: tool_name.clone(),
                                summary,
                            });

                            messages.push(serde_json::json!({
                                "role": "tool",
                                "tool_call_id": tool_call_id,
                                "content": result_text
                            }));
                        }
                        if round + 1 >= max_tool_rounds {
                            log::warn!("[AI] OpenAI hit tool round limit ({})", max_tool_rounds);
                            let _ = on_event.send(AiStreamEvent::ToolLimitReached { rounds: max_tool_rounds });
                            break;
                        }
                        let _ = on_event.send(AiStreamEvent::Thinking);
                    } else {
                        log::info!("[AI] OpenAI stream complete (finish_reason={})", finish_reason);
                        break;
                    }
                }
                Ok(())
            } else {
                let body = serde_json::json!({
                    "model": model,
                    "stream": true,
                    "messages": messages,
                    "temperature": 0.3
                });
                let mut resp = http
                    .post(format!("{}/chat/completions", base))
                    .header("Authorization", format!("Bearer {}", request.api_key))
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("OpenAI API error: {}", text));
                }
                stream_sse(&mut resp, &on_event, &mut full_content, |json| {
                    json["choices"][0]["delta"]["content"].as_str()
                }).await
            }
        }
    };

    match result {
        Ok(()) => {
            let sql = extract_sql_from_response(&full_content);
            log::info!("[AI] Stream finished successfully ({} chars, sql={})", full_content.len(), sql.is_some());

            // Persist final assistant message if not already persisted by the tool loop
            if !session_id.is_empty() && !full_content.is_empty() {
                let current_count = app_db.get_message_count(&session_id).unwrap_or(0);
                let last_db_msg = app_db.load_thread_messages(&session_id).ok()
                    .and_then(|msgs| msgs.last().cloned());
                let already_persisted = last_db_msg.as_ref()
                    .map_or(false, |m| m.role == "assistant");
                if !already_persisted {
                    persist_llm_message(
                        &app_db, &session_id, current_count, "assistant", &model_id,
                        &[("text".to_string(), serde_json::json!({"text": &full_content}))],
                    );
                }
            }

            let _ = on_event.send(AiStreamEvent::Done {
                content: full_content,
                sql,
            });
            Ok(())
        }
        Err(e) => {
            log::error!("[AI] Stream failed: {}", e);
            let _ = on_event.send(AiStreamEvent::Error {
                message: e.clone(),
            });
            Err(e)
        }
    }
}

// ─── AI Quick Fix (non-streaming) ───

#[tauri::command]
pub async fn ai_quick_fix(request: AiQuickFixRequest) -> Result<AiQuickFixResponse, String> {
    let http = reqwest::Client::new();

    let db_name = if request.db_type == "sqlite" { "SQLite" } else { "PostgreSQL" };
    let extra_rule = if request.db_type == "sqlite" {
        " Write valid SQLite SQL only — no ::type casts, no ILIKE, no INTERVAL, no schema-qualified table names."
    } else { "" };
    let system_prompt = format!(
        "You are a {db_name} error fixer. Given a query and its error, return ONLY a JSON object \
         with two fields: \"fixed_sql\" containing the corrected SQL, and \"explanation\" with a \
         brief one-sentence explanation of what was wrong. No markdown, no code fences, just raw JSON.{extra_rule}\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "Fix this query:\n```sql\n{}\n```\n\nError: {}",
        request.query, request.error
    );

    let response_text = call_ai_simple(
        &http,
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        &system_prompt,
        &user_message,
    )
    .await?;

    let cleaned = response_text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    match serde_json::from_str::<AiQuickFixResponse>(cleaned) {
        Ok(fix) => Ok(fix),
        Err(_) => {
            if let Some(sql) = extract_sql_from_response(&response_text) {
                Ok(AiQuickFixResponse {
                    fixed_sql: sql,
                    explanation: "Fixed the query".to_string(),
                })
            } else {
                Err(format!("Failed to parse fix response: {}", &response_text[..response_text.len().min(200)]))
            }
        }
    }
}

// ─── AI Explain Plan ───

#[tauri::command]
pub async fn ai_explain_plan(
    request: crate::types::AiExplainPlanRequest,
) -> Result<crate::types::AiExplainPlanResponse, String> {
    let http = reqwest::Client::new();

    let system_prompt = format!(
        "You are a PostgreSQL query performance expert. Analyze the EXPLAIN plan and return ONLY \
         a JSON object with these fields:\n\
         - \"summary\": A 2-3 sentence plain-English explanation of what the query does and how the \
           database executes it. Mention total execution time if available.\n\
         - \"bottlenecks\": An array of strings, each describing a specific performance issue found \
           in the plan (e.g. sequential scans on large tables, high row removal from filters, \
           nested loops with many iterations, sort operations on large sets). Empty array if the \
           plan looks efficient.\n\
         - \"suggestions\": An array of objects, each with \"description\" (what to do and why) and \
           optionally \"sql\" (the DDL/DML to implement it, e.g. CREATE INDEX). Empty array if no \
           improvements are needed.\n\n\
         No markdown, no code fences, just raw JSON.\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "Analyze this query plan:\n\nSQL:\n```sql\n{}\n```\n\nEXPLAIN output:\n```json\n{}\n```",
        request.sql, request.plan_json
    );

    let response_text = call_ai_simple(
        &http,
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        &system_prompt,
        &user_message,
    )
    .await?;

    let cleaned = response_text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    match serde_json::from_str::<crate::types::AiExplainPlanResponse>(cleaned) {
        Ok(result) => Ok(result),
        Err(_) => {
            Ok(crate::types::AiExplainPlanResponse {
                summary: response_text.trim().to_string(),
                bottlenecks: vec![],
                suggestions: vec![],
            })
        }
    }
}

// ─── AI Tab Naming (non-streaming) ───

#[tauri::command]
pub async fn ai_tab_name(request: AiTabNameRequest) -> Result<String, String> {
    let http = reqwest::Client::new();

    let system_prompt = "You name SQL queries. Given a SQL query, return ONLY a short title \
         (3-5 words, no quotes, no punctuation except spaces). Examples: \
         'Users by order count', 'Recent transactions', 'Product inventory summary'.";

    let user_message = format!("Name this query:\n{}", request.sql);

    let name = call_ai_simple(
        &http,
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        system_prompt,
        &user_message,
    )
    .await?;

    Ok(name.trim().trim_matches('"').trim_matches('\'').to_string())
}

// ─── AI Generate SQL (NL → SQL prompt bar) ───

fn build_generate_sql_system_prompt(table_listing: &str, is_sqlite: bool) -> String {
    let db_name = if is_sqlite { "SQLite" } else { "PostgreSQL" };
    let query_rules = if is_sqlite {
        "QUERY RULES:\n\
         - Write valid SQLite SQL. Use CTEs, window functions, JOINs, subqueries as needed.\n\
         - Use LIKE for text matching (case-insensitive for ASCII in SQLite). Do NOT use ILIKE.\n\
         - Handle relative dates with SQLite functions: date('now'), datetime('now'), \
           date('now', '-7 days'), strftime(...).\n\
         - Do NOT use PostgreSQL syntax: no ::type casts, no INTERVAL, no ILIKE, no date_trunc, \
           no generate_series, no DISTINCT ON.\n\
         - Do NOT use schema-qualified table names like \"main\".\"table\" — just use \"table\".\n\
         - Alias columns clearly when the output includes computed expressions.\n\
         - If the user says to modify the current query, refine it — don't start from scratch."
    } else {
        "QUERY RULES:\n\
         - Write valid PostgreSQL. Use CTEs, window functions, JOINs, subqueries as needed.\n\
         - Prefer ILIKE for text matching unless the user asks for exact match.\n\
         - Handle relative dates: CURRENT_DATE, CURRENT_TIMESTAMP, date_trunc, intervals.\n\
         - Alias columns clearly when the output includes computed expressions.\n\
         - If the user says to modify the current query, refine it — don't start from scratch."
    };
    format!(
        "You are a {db_name} query generator embedded in a SQL editor. The user describes what \
         they want in natural language and you produce the SQL.\n\n\
         TOOLS — use them to investigate before writing the final query:\n\
         - run_readonly_query: sample data, check distinct values, verify column names and types. \
           Use this when you're unsure about values, formats, or relationships.\n\
         - describe_table: get column names, types, PKs, indexes, FKs for any table. \
           ALWAYS call this for tables you plan to query — do not guess column names.\n\
         - list_tables: see all tables in a schema to find relevant tables.\n\n\
         WHEN READY, call resolve_query with your final SQL. This is required.\n\n\
         {query_rules}\n\n\
         WORKFLOW:\n\
         1. Look at the table listing below to identify relevant tables.\n\
         2. Call describe_table on those tables to get exact column names and types.\n\
         3. If unsure about data values or formats, use run_readonly_query to sample.\n\
         4. Call resolve_query with the final SQL.\n\n\
         AVAILABLE TABLES:\n{table_listing}",
    )
}

const GENERATE_TOOLS_OPENAI: &str = r#"[
  {"type":"function","function":{"name":"run_readonly_query","description":"Run a read-only SELECT query to sample data, check values, or verify assumptions. Returns up to 20 rows.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"describe_table","description":"Get column names, types, nullability, PKs, indexes, and foreign keys for a table.","parameters":{"type":"object","properties":{"schema":{"type":"string","default":"public"},"table":{"type":"string"}},"required":["table"]}}},
  {"type":"function","function":{"name":"list_tables","description":"List all tables and views in a schema with estimated row counts.","parameters":{"type":"object","properties":{"schema":{"type":"string","default":"public"}},"required":[]}}},
  {"type":"function","function":{"name":"resolve_query","description":"Return the final generated SQL query. MUST be called exactly once to deliver the result.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The complete SQL query"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"]}}}
]"#;

const GENERATE_TOOLS_ANTHROPIC: &str = r#"[
  {"name":"run_readonly_query","description":"Run a read-only SELECT query to sample data, check values, or verify assumptions. Returns up to 20 rows.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}},
  {"name":"describe_table","description":"Get column names, types, nullability, PKs, indexes, and foreign keys for a table.","input_schema":{"type":"object","properties":{"schema":{"type":"string","default":"public"},"table":{"type":"string"}},"required":["table"]}},
  {"name":"list_tables","description":"List all tables and views in a schema with estimated row counts.","input_schema":{"type":"object","properties":{"schema":{"type":"string","default":"public"}},"required":[]}},
  {"name":"resolve_query","description":"Return the final generated SQL query. MUST be called exactly once to deliver the result.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The complete SQL query"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"]}}
]"#;

fn parse_generate_fallback(text: &str) -> Result<AiGenerateSqlResponse, String> {
    let cleaned = text.trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Ok(resp) = serde_json::from_str::<AiGenerateSqlResponse>(cleaned) {
        return Ok(resp);
    }
    if let Some(sql) = extract_sql_from_response(text) {
        return Ok(AiGenerateSqlResponse {
            sql,
            explanation: "Generated query".to_string(),
        });
    }
    Err(format!("Failed to parse response: {}", &text[..text.len().min(300)]))
}

#[tauri::command]
pub async fn ai_generate_sql(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    request: AiGenerateSqlRequest,
) -> Result<AiGenerateSqlResponse, String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let conn_id = &request.connection_id;

    let is_sqlite = {
        let manager = db.lock().await;
        matches!(manager.get_conn(conn_id)?, DbConn::Sqlite(_))
    };

    let table_listing = {
        let manager = db.lock().await;
        let conn = manager.get_conn(conn_id)?;
        drop(manager);
        match conn {
            DbConn::Sqlite(c) => {
                let tables = tokio::task::spawn_blocking(move || crate::sqlite::get_tables(&c, "main"))
                    .await.map_err(|e| e.to_string())??;
                let mut listing = String::new();
                for t in &tables {
                    listing.push_str(&format!("  {} ({}, ~{} rows)\n", t.name,
                        if t.table_type == "VIEW" { "view" } else { "table" },
                        t.row_count_estimate.unwrap_or(0)));
                }
                if listing.is_empty() { "(no tables found)".to_string() } else { listing }
            }
            DbConn::Postgres(client) => {
                let rows = client
                    .query(
                        "SELECT n.nspname, c.relname, \
                         CASE c.relkind WHEN 'r' THEN 'table' WHEN 'v' THEN 'view' WHEN 'm' THEN 'matview' END, \
                         c.reltuples::bigint \
                         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                         WHERE n.nspname NOT IN ('pg_catalog','information_schema','pg_toast') \
                           AND c.relkind IN ('r','v','m') \
                         ORDER BY n.nspname, c.relname",
                        &[],
                    )
                    .await
                    .map_err(pg_err_str)?;
                let mut listing = String::new();
                for row in &rows {
                    let schema: String = row.get(0);
                    let table: String = row.get(1);
                    let kind: String = row.get(2);
                    let est: i64 = row.get(3);
                    listing.push_str(&format!("  {}.{} ({}, ~{} rows)\n", schema, table, kind, est));
                }
                if listing.is_empty() { "(no tables found)".to_string() } else { listing }
            }
        }
    };

    let system_prompt = build_generate_sql_system_prompt(&table_listing, is_sqlite);

    let user_message = if let Some(ref existing) = request.current_sql {
        if !existing.trim().is_empty() {
            format!(
                "Current query in the editor:\n```sql\n{}\n```\n\nInstruction: {}",
                existing, request.prompt
            )
        } else {
            request.prompt.clone()
        }
    } else {
        request.prompt.clone()
    };

    let max_rounds = 6;

    match request.provider.as_str() {
        "anthropic" => {
            let model = request.model.as_deref().unwrap_or("claude-haiku-4-5");
            let tools: serde_json::Value = serde_json::from_str(GENERATE_TOOLS_ANTHROPIC).unwrap();
            let mut messages = vec![serde_json::json!({"role": "user", "content": user_message})];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "model": model,
                    "max_tokens": 2048,
                    "system": system_prompt,
                    "tools": tools,
                    "messages": messages
                });
                let resp = http
                    .post("https://api.anthropic.com/v1/messages")
                    .header("x-api-key", &request.api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Anthropic API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let content = json["content"].as_array().cloned().unwrap_or_default();
                let stop_reason = json["stop_reason"].as_str().unwrap_or("");

                let mut tool_results: Vec<serde_json::Value> = Vec::new();
                let mut resolved: Option<AiGenerateSqlResponse> = None;

                for block in &content {
                    if block["type"] == "tool_use" {
                        let name = block["name"].as_str().unwrap_or("");
                        let input = &block["input"];
                        let id = block["id"].as_str().unwrap_or("");

                        if name == "resolve_query" {
                            resolved = Some(AiGenerateSqlResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                            tool_results.push(serde_json::json!({
                                "type": "tool_result",
                                "tool_use_id": id,
                                "content": "Query resolved."
                            }));
                        } else {
                            let result = execute_filter_tool(&db, conn_id, name, input).await
                                .unwrap_or_else(|e| format!("Error: {}", e));
                            tool_results.push(serde_json::json!({
                                "type": "tool_result",
                                "tool_use_id": id,
                                "content": truncate_utf8(&result, 4000)
                            }));
                        }
                    }
                }

                if let Some(result) = resolved {
                    return Ok(result);
                }

                messages.push(serde_json::json!({"role": "assistant", "content": content}));

                if stop_reason == "tool_use" && !tool_results.is_empty() {
                    messages.push(serde_json::json!({"role": "user", "content": tool_results}));
                } else {
                    let text_content: String = content.iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>().join("");
                    return parse_generate_fallback(&text_content);
                }
            }

            let body = serde_json::json!({
                "model": model,
                "max_tokens": 2048,
                "system": system_prompt,
                "tools": tools,
                "tool_choice": {"type": "tool", "name": "resolve_query"},
                "messages": messages
            });
            if let Ok(resp) = http
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", &request.api_key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(&body)
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    for block in json["content"].as_array().unwrap_or(&vec![]) {
                        if block["type"] == "tool_use" && block["name"] == "resolve_query" {
                            return Ok(AiGenerateSqlResponse {
                                sql: block["input"]["sql"].as_str().unwrap_or("").to_string(),
                                explanation: block["input"]["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                }
            }
            Err("Query generation exceeded maximum rounds".to_string())
        }

        "gemini" => {
            let model = request.model.as_deref().unwrap_or("gemini-2.5-flash");
            let tools = openai_tools_to_gemini(GENERATE_TOOLS_OPENAI);
            let mut contents = vec![serde_json::json!({"role": "user", "parts": [{"text": user_message}]})];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "contents": contents,
                    "systemInstruction": {"parts": [{"text": system_prompt}]},
                    "tools": tools,
                    "generationConfig": {"temperature": 0.2, "maxOutputTokens": 2048}
                });
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                    model, request.api_key
                );
                let resp = http
                    .post(&url)
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Gemini API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let parts = json["candidates"][0]["content"]["parts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();

                let mut function_calls: Vec<(String, serde_json::Value)> = Vec::new();
                let mut text_content = String::new();
                let mut resolved: Option<AiGenerateSqlResponse> = None;

                for part in &parts {
                    if let Some(t) = part["text"].as_str() {
                        text_content.push_str(t);
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc["name"].as_str().unwrap_or("");
                        let args = &fc["args"];
                        if name == "resolve_query" {
                            resolved = Some(AiGenerateSqlResponse {
                                sql: args["sql"].as_str().unwrap_or("").to_string(),
                                explanation: args["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        } else {
                            function_calls.push((name.to_string(), args.clone()));
                        }
                    }
                }

                if let Some(result) = resolved {
                    return Ok(result);
                }

                contents.push(serde_json::json!({"role": "model", "parts": parts}));

                if !function_calls.is_empty() {
                    let mut response_parts: Vec<serde_json::Value> = Vec::new();
                    for (name, args) in &function_calls {
                        let result = execute_filter_tool(&db, conn_id, &name, &args)
                            .await
                            .unwrap_or_else(|e| format!("Error: {}", e));
                        response_parts.push(serde_json::json!({
                            "functionResponse": {
                                "name": name,
                                "response": {"content": truncate_utf8(&result, 4000)}
                            }
                        }));
                    }
                    contents.push(serde_json::json!({"role": "user", "parts": response_parts}));
                } else {
                    return parse_generate_fallback(&text_content);
                }
            }

            let body = serde_json::json!({
                "contents": contents,
                "systemInstruction": {"parts": [{"text": system_prompt}]},
                "tools": tools,
                "toolConfig": {
                    "functionCallingConfig": {
                        "mode": "ANY",
                        "allowedFunctionNames": ["resolve_query"]
                    }
                },
                "generationConfig": {"temperature": 0.2, "maxOutputTokens": 2048}
            });
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model, request.api_key
            );
            if let Ok(resp) = http.post(&url).json(&body).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(parts) = json["candidates"][0]["content"]["parts"].as_array() {
                        for part in parts {
                            if let Some(fc) = part.get("functionCall") {
                                if fc["name"].as_str() == Some("resolve_query") {
                                    return Ok(AiGenerateSqlResponse {
                                        sql: fc["args"]["sql"].as_str().unwrap_or("").to_string(),
                                        explanation: fc["args"]["explanation"].as_str().unwrap_or("").to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            Err("Query generation exceeded maximum rounds".to_string())
        }

        "ollama" => {
            let base = request.base_url.as_deref().unwrap_or("http://localhost:11434");
            let model = request.model.as_deref().unwrap_or("llama3");
            let body = serde_json::json!({
                "model": model,
                "stream": false,
                "messages": [
                    {"role": "system", "content": format!(
                        "{}\n\nIMPORTANT: You cannot use tools. Return ONLY a JSON object with \
                         \"sql\" and \"explanation\" fields. No markdown, no code fences.",
                        system_prompt
                    )},
                    {"role": "user", "content": user_message}
                ]
            });
            let resp = http
                .post(format!("{}/api/chat", base))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            let text = json["message"]["content"].as_str().unwrap_or("");
            parse_generate_fallback(text)
        }

        "claude-cli" => {
            run_claude_cli_generate_sql(
                &app,
                &db,
                &request.connection_id,
                &system_prompt,
                &user_message,
                request.model.as_deref(),
            )
            .await
        }

        _ => {
            let base = request.base_url.as_deref().unwrap_or("https://api.openai.com/v1");
            let model = request.model.as_deref().unwrap_or("gpt-4o-mini");
            let tools: serde_json::Value = serde_json::from_str(GENERATE_TOOLS_OPENAI).unwrap();
            let mut messages = vec![
                serde_json::json!({"role": "system", "content": system_prompt}),
                serde_json::json!({"role": "user", "content": user_message}),
            ];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "model": model,
                    "messages": messages,
                    "tools": tools,
                    "temperature": 0.2
                });
                let resp = http
                    .post(format!("{}/chat/completions", base))
                    .header("Authorization", format!("Bearer {}", request.api_key))
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("OpenAI API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let choice = &json["choices"][0];
                let message = &choice["message"];
                let finish_reason = choice["finish_reason"].as_str().unwrap_or("");

                messages.push(message.clone());

                if let Some(tool_calls) = message["tool_calls"].as_array() {
                    let mut resolved: Option<AiGenerateSqlResponse> = None;

                    for tc in tool_calls {
                        let name = tc["function"]["name"].as_str().unwrap_or("");
                        let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
                        let id = tc["id"].as_str().unwrap_or("");
                        let input: serde_json::Value = serde_json::from_str(args_str)
                            .unwrap_or_else(|_| serde_json::json!({}));

                        if name == "resolve_query" {
                            resolved = Some(AiGenerateSqlResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                            messages.push(serde_json::json!({
                                "role": "tool",
                                "tool_call_id": id,
                                "content": "Query resolved."
                            }));
                        } else {
                            let result = execute_filter_tool(&db, conn_id, name, &input).await
                                .unwrap_or_else(|e| format!("Error: {}", e));
                            messages.push(serde_json::json!({
                                "role": "tool",
                                "tool_call_id": id,
                                "content": truncate_utf8(&result, 4000)
                            }));
                        }
                    }

                    if let Some(result) = resolved {
                        return Ok(result);
                    }
                } else if finish_reason != "tool_calls" {
                    let text = message["content"].as_str().unwrap_or("");
                    return parse_generate_fallback(text);
                }
            }

            let body = serde_json::json!({
                "model": model,
                "messages": messages,
                "tools": tools,
                "tool_choice": {"type": "function", "function": {"name": "resolve_query"}},
                "temperature": 0.2
            });
            if let Ok(resp) = http
                .post(format!("{}/chat/completions", base))
                .header("Authorization", format!("Bearer {}", request.api_key))
                .json(&body)
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(tc) = json["choices"][0]["message"]["tool_calls"].as_array().and_then(|a| a.first()) {
                        if let Ok(input) = serde_json::from_str::<serde_json::Value>(
                            tc["function"]["arguments"].as_str().unwrap_or("{}")
                        ) {
                            return Ok(AiGenerateSqlResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                }
            }
            Err("Query generation exceeded maximum rounds".to_string())
        }
    }
}

/// Claude CLI implementation for SQL generation.
/// Uses MCP tools for DB discovery, then extracts the final SQL via structured output.
async fn run_claude_cli_generate_sql(
    app: &AppHandle,
    db: &SharedDbManager,
    connection_id: &str,
    system_prompt: &str,
    user_message: &str,
    model: Option<&str>,
) -> Result<AiGenerateSqlResponse, String> {
    let claude_path = find_claude_binary()?;
    let mcp_state: tauri::State<'_, McpServerState> = app.state();
    let mcp_addr = mcp_state.addr;
    let conversations = mcp_state.conversations.clone();
    let has_db = !connection_id.is_empty();

    if has_db {
        let noop_channel = tauri::ipc::Channel::<AiStreamEvent>::new(|_| Ok(()));
        register_conversation(
            &conversations,
            connection_id,
            McpConversationContext {
                on_event: noop_channel,
                app_handle: app.clone(),
                tool_results: std::sync::Mutex::new(Vec::new()),
            },
        )
        .await;
    }

    let prompt = format!(
        "{}\n\nUse the available tools to investigate the database schema, then respond with ONLY a JSON object containing \
         \"sql\" and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
        user_message
    );

    let mut cmd = tokio::process::Command::new(&claude_path);
    cmd.arg("-p")
        .arg(&prompt)
        .arg("--system-prompt")
        .arg(system_prompt)
        .arg("--output-format")
        .arg("json")
        .arg("--no-session-persistence")
        .arg("--max-turns").arg("30")
        .arg("--json-schema")
        .arg(r#"{"type":"object","properties":{"sql":{"type":"string"},"explanation":{"type":"string"}},"required":["sql","explanation"]}"#);

    if let Some(m) = model {
        if !m.is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    if has_db {
        let config = serde_json::json!({
            "mcpServers": {
                "selekt": {
                    "type": "http",
                    "url": format!("http://{}/mcp/{}", mcp_addr, connection_id)
                }
            }
        });
        let tmp_dir = std::env::temp_dir().join("selekt-mcp");
        std::fs::create_dir_all(&tmp_dir).ok();
        let config_path = tmp_dir.join(format!("mcp-gen-{}.json", connection_id));
        std::fs::write(&config_path, serde_json::to_string_pretty(&config).unwrap())
            .map_err(|e| format!("Failed to write MCP config: {}", e))?;
        cmd.arg("--mcp-config").arg(&config_path)
            .arg("--strict-mcp-config")
            .arg("--allowedTools").arg("mcp__selekt__run_readonly_query,mcp__selekt__describe_table,mcp__selekt__list_tables,mcp__selekt__list_schemas");
    } else {
        cmd.arg("--tools").arg("");
    }

    let output = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to run claude: {}", e))?;

    if has_db {
        unregister_conversation(&conversations, connection_id).await;
    }

    let stderr_str = String::from_utf8_lossy(&output.stderr);
    let stdout_str = String::from_utf8_lossy(&output.stdout);
    log::info!("[AI] Claude CLI generate_sql exit={}, stdout={} bytes, stderr={} bytes",
        output.status.code().unwrap_or(-1), stdout_str.len(), stderr_str.len());

    if !output.status.success() {
        log::error!("[AI] Claude CLI generate_sql stderr: {}", stderr_str);
        return Err(format!("Claude CLI error: {}", stderr_str));
    }

    if stdout_str.trim().is_empty() {
        log::error!("[AI] Claude CLI generate_sql: empty stdout");
        return Err("Claude CLI returned empty output".to_string());
    }

    let json: serde_json::Value = serde_json::from_str(&stdout_str)
        .map_err(|e| {
            log::error!("[AI] Claude CLI generate_sql parse error: {}. Raw output: {}", e, &stdout_str[..stdout_str.len().min(500)]);
            format!("Failed to parse Claude CLI output: {}", e)
        })?;

    log::debug!("[AI] Claude CLI generate_sql JSON keys: {:?}", json.as_object().map(|o| o.keys().collect::<Vec<_>>()));

    if let Some(structured) = json.get("structured_output") {
        return Ok(AiGenerateSqlResponse {
            sql: structured["sql"].as_str().unwrap_or("").to_string(),
            explanation: structured["explanation"].as_str().unwrap_or("").to_string(),
        });
    }

    if let Some(result_text) = json["result"].as_str() {
        return parse_generate_fallback(result_text);
    }

    log::error!("[AI] Claude CLI generate_sql: no structured_output or result in response: {}", &stdout_str[..stdout_str.len().min(500)]);
    Err("No result from Claude CLI".to_string())
}

// ─── AI Inline Edit (for codemirror-ai) ───

#[tauri::command]
pub async fn ai_inline_edit(request: AiInlineEditRequest) -> Result<String, String> {
    let http = reqwest::Client::new();

    let db_name = if request.db_type == "sqlite" { "SQLite" } else { "PostgreSQL" };
    let extra_rule = if request.db_type == "sqlite" {
        " Write valid SQLite SQL only — no ::type casts, no ILIKE, no INTERVAL, no schema-qualified table names."
    } else { "" };
    let system_prompt = format!(
        "You are a {db_name} SQL editor. The user will give you a selected piece of SQL code \
         with surrounding context and an instruction. Return ONLY the replacement SQL code — \
         no explanations, no markdown fences, no commentary. The output must be valid SQL that \
         can be inserted directly in place of the selection.{extra_rule}\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );

    let user_message = format!(
        "INSTRUCTION: {}\n\n\
         CODE BEFORE SELECTION:\n{}\n\n\
         SELECTED CODE:\n{}\n\n\
         CODE AFTER SELECTION:\n{}\n\n\
         Return ONLY the replacement for the selected code.",
        request.prompt,
        request.code_before,
        request.selection,
        request.code_after
    );

    let result = call_ai_simple(
        &http,
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        &system_prompt,
        &user_message,
    )
    .await?;

    let trimmed = result
        .trim()
        .trim_start_matches("```sql")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    Ok(trimmed.to_string())
}

/// Simple non-streaming AI call shared by quick-fix and tab-naming.
async fn call_ai_simple(
    http: &reqwest::Client,
    provider: &str,
    api_key: &str,
    model: Option<&str>,
    base_url: Option<&str>,
    system_prompt: &str,
    user_message: &str,
) -> Result<String, String> {
    match provider {
        "anthropic" => {
            let model = model.unwrap_or("claude-haiku-4-5");
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 1024,
                "system": system_prompt,
                "messages": [{"role": "user", "content": user_message}]
            });
            let resp = http
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            if let Some(error) = json.get("error") {
                return Err(format!("Anthropic API error: {}", error));
            }
            Ok(json["content"][0]["text"].as_str().unwrap_or("").to_string())
        }
        "gemini" => {
            let model = model.unwrap_or("gemini-2.5-flash");
            let body = serde_json::json!({
                "contents": [{"role": "user", "parts": [{"text": user_message}]}],
                "systemInstruction": {"parts": [{"text": system_prompt}]},
                "generationConfig": {"temperature": 0.2, "maxOutputTokens": 1024}
            });
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model, api_key
            );
            let resp = http
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            if !resp.status().is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(format!("Gemini API error: {}", text));
            }
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            if let Some(error) = json.get("error") {
                return Err(format!("Gemini API error: {}", error));
            }
            Ok(json["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string())
        }
        "ollama" => {
            let base = base_url.unwrap_or("http://localhost:11434");
            let model = model.unwrap_or("llama3");
            let body = serde_json::json!({
                "model": model,
                "stream": false,
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_message}
                ]
            });
            let resp = http
                .post(format!("{}/api/chat", base))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            Ok(json["message"]["content"].as_str().unwrap_or("").to_string())
        }
        "claude-cli" => {
            call_claude_cli_simple(system_prompt, user_message, model).await
        }
        _ => {
            let base = base_url.unwrap_or("https://api.openai.com/v1");
            let model = model.unwrap_or("gpt-4o-mini");
            let body = serde_json::json!({
                "model": model,
                "messages": [
                    {"role": "system", "content": system_prompt},
                    {"role": "user", "content": user_message}
                ],
                "temperature": 0.2
            });
            let resp = http
                .post(format!("{}/chat/completions", base))
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            if let Some(error) = json.get("error") {
                return Err(format!("API error: {}", error));
            }
            Ok(json["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string())
        }
    }
}

// ─── Claude CLI Provider ───

/// Resolve the Claude CLI binary path.
fn find_claude_binary() -> Result<String, String> {
    // Check common locations
    for candidate in &["claude", "/usr/local/bin/claude", "/opt/homebrew/bin/claude"] {
        if let Ok(output) = std::process::Command::new("which")
            .arg(candidate)
            .output()
        {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path.is_empty() {
                    return Ok(path);
                }
            }
        }
    }
    Err("Claude Code CLI not found. Install it from https://code.claude.com".to_string())
}

/// Write a temporary MCP config file for this session.
fn write_mcp_config(mcp_addr: &std::net::SocketAddr, connection_id: &str) -> Result<std::path::PathBuf, String> {
    let config = serde_json::json!({
        "mcpServers": {
            "selekt": {
                "type": "http",
                "url": format!("http://{}/mcp/{}", mcp_addr, connection_id)
            }
        }
    });

    let tmp_dir = std::env::temp_dir().join("selekt-mcp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed to create temp dir: {}", e))?;
    let config_path = tmp_dir.join(format!("mcp-{}.json", connection_id));
    std::fs::write(&config_path, serde_json::to_string_pretty(&config).unwrap())
        .map_err(|e| format!("Failed to write MCP config: {}", e))?;
    Ok(config_path)
}

const FC_OPEN: &str = "<function_calls>";
const FC_CLOSE: &str = "</function_calls>";

/// Incrementally strips Claude's text-based `<function_calls> … </function_calls>`
/// tool-call XML out of a streaming text response so the raw markup is never
/// shown to the user. `push` returns only the prose that is safe to display now;
/// bytes that might be the start of an `<function_calls>` marker are held back
/// until more text arrives.
#[derive(Default)]
struct ToolXmlFilter {
    pending: String,
    in_block: bool,
}

impl ToolXmlFilter {
    fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        let mut out = String::new();
        loop {
            if self.in_block {
                if let Some(pos) = self.pending.find(FC_CLOSE) {
                    self.pending.drain(..pos + FC_CLOSE.len());
                    self.in_block = false;
                } else {
                    break;
                }
            } else if let Some(pos) = self.pending.find(FC_OPEN) {
                out.push_str(&self.pending[..pos]);
                self.pending.drain(..pos + FC_OPEN.len());
                self.in_block = true;
            } else {
                let hold = tail_prefix_len(&self.pending, FC_OPEN);
                let emit_to = self.pending.len() - hold;
                out.push_str(&self.pending[..emit_to]);
                self.pending.drain(..emit_to);
                break;
            }
        }
        out
    }

    fn finish(&mut self) -> String {
        if self.in_block {
            self.pending.clear();
            String::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

/// Number of trailing bytes of `buf` that form a prefix of `marker` (so an
/// incremental parser can hold them back in case the marker is split across
/// chunks). `marker` must be ASCII.
fn tail_prefix_len(buf: &str, marker: &str) -> usize {
    let max = marker.len().min(buf.len());
    for k in (1..=max).rev() {
        let tail = &buf.as_bytes()[buf.len() - k..];
        if marker.as_bytes().starts_with(tail) {
            return k;
        }
    }
    0
}

/// Split assistant text into the visible prose (with `<function_calls>` blocks
/// removed) and the list of parsed tool calls `(tool_name, input_json)`.
fn strip_tool_call_xml(text: &str) -> (String, Vec<(String, serde_json::Value)>) {
    let mut prose = String::new();
    let mut calls: Vec<(String, serde_json::Value)> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(FC_OPEN) {
        prose.push_str(&rest[..start]);
        let after = &rest[start + FC_OPEN.len()..];
        match after.find(FC_CLOSE) {
            Some(end) => {
                parse_invokes(&after[..end], &mut calls);
                rest = &after[end + FC_CLOSE.len()..];
            }
            None => {
                parse_invokes(after, &mut calls);
                rest = "";
                break;
            }
        }
    }
    prose.push_str(rest);
    (prose, calls)
}

/// Parse `<invoke name="tool"><parameter name="p">value</parameter>…</invoke>`
/// entries out of the body of a `<function_calls>` block.
fn parse_invokes(block: &str, calls: &mut Vec<(String, serde_json::Value)>) {
    let mut rest = block;
    while let Some(s) = rest.find("<invoke") {
        let after = &rest[s..];
        let name = extract_xml_attr(after, "name").unwrap_or_default();
        let (body, next) = match after.find("</invoke>") {
            Some(e) => (&after[..e], &after[e + "</invoke>".len()..]),
            None => (after, ""),
        };
        let mut obj = serde_json::Map::new();
        let mut pbody = body;
        while let Some(ps) = pbody.find("<parameter") {
            let pafter = &pbody[ps..];
            let pname = extract_xml_attr(pafter, "name").unwrap_or_default();
            let Some(gt) = pafter.find('>') else { break };
            let vstart = &pafter[gt + 1..];
            let Some(pe) = vstart.find("</parameter>") else { break };
            if !pname.is_empty() {
                obj.insert(pname, serde_json::Value::String(unescape_xml(vstart[..pe].trim())));
            }
            pbody = &vstart[pe + "</parameter>".len()..];
        }
        if !name.is_empty() {
            calls.push((name, serde_json::Value::Object(obj)));
        }
        if next.is_empty() {
            break;
        }
        rest = next;
    }
}

/// Extract an attribute value from an opening XML tag, e.g. `name="foo"`.
fn extract_xml_attr(s: &str, attr: &str) -> Option<String> {
    let needle = format!("{}=\"", attr);
    let i = s.find(&needle)?;
    let after = &s[i + needle.len()..];
    let end = after.find('"')?;
    Some(after[..end].to_string())
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Run a single Claude CLI invocation and stream results back via the event channel.
async fn run_claude_cli(
    app: &AppHandle,
    db: &SharedDbManager,
    on_event: &Channel<AiStreamEvent>,
    connection_id: &str,
    system_prompt: &str,
    user_message: &str,
    db_messages: &[LlmMessageWithContents],
    full_content: &mut String,
    has_db: bool,
    model: Option<&str>,
    session_id: &str,
    model_id: &str,
) -> Result<(), String> {
    let claude_path = find_claude_binary()?;
    log::info!("[AI] Claude CLI binary: {}", claude_path);

    let mcp_state: tauri::State<'_, McpServerState> = app.state();
    let mcp_addr = mcp_state.addr;
    let conversations = mcp_state.conversations.clone();

    // Register conversation context so MCP server can dispatch UI actions
    if has_db {
        register_conversation(
            &conversations,
            connection_id,
            McpConversationContext {
                on_event: on_event.clone(),
                app_handle: app.clone(),
                tool_results: std::sync::Mutex::new(Vec::new()),
            },
        )
        .await;
    }

    // Build user message with conversation history prepended
    let history_xml = history_to_claude_cli_xml(&db_messages);
    let effective_message = if history_xml.is_empty() {
        user_message.to_string()
    } else {
        format!("{}\n\n{}", history_xml, user_message)
    };

    let mut cmd = tokio::process::Command::new(&claude_path);
    cmd.arg("-p")
        .arg(&effective_message)
        .arg("--system-prompt")
        .arg(system_prompt)
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages")
        .arg("--no-session-persistence")
        .arg("--max-turns")
        .arg("50");

    if let Some(m) = model {
        if !m.is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    // Lock Claude Code down to a pure harness for the app: `--tools ""` disables
    // the entire built-in tool set (Bash, Read, Edit, WebFetch, ToolSearch, …)
    // so the model can only use the tools we hand it. Without a DB connection
    // that means no tools at all (plain Q&A); with one, only the selekt MCP
    // tools configured below.
    cmd.arg("--tools").arg("");

    if has_db {
        let mcp_config_path = write_mcp_config(&mcp_addr, connection_id)?;
        // Claude Code 2.1.x flipped "tool search" on by default: MCP tool
        // definitions are DEFERRED and only surfaced on demand via the built-in
        // `ToolSearch` tool instead of being loaded upfront. But `--tools ""`
        // (above) disables ToolSearch, so the selekt tools became impossible to
        // discover and the model narrated `<function_calls>` XML as plain text
        // instead of invoking them. `ENABLE_TOOL_SEARCH=false` restores the
        // pre-upgrade behavior of loading all MCP tool definitions upfront so
        // the model calls them directly — verified against Claude Code 2.1.198.
        // See https://code.claude.com/docs/en/agent-sdk/tool-search
        cmd.env("ENABLE_TOOL_SEARCH", "false");
        // `mcp__selekt` is the documented server-scope allow rule, which
        // auto-approves every selekt tool in non-interactive (`-p`) mode.
        cmd.arg("--mcp-config").arg(&mcp_config_path)
            .arg("--strict-mcp-config")
            .arg("--allowedTools").arg("mcp__selekt");
    }

    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    log::info!("[AI] Spawning Claude CLI: {} -p <msg> --system-prompt <prompt> --output-format stream-json --no-session-persistence --max-turns 50 --tools ''{}{}",
        claude_path,
        model.map(|m| format!(" --model {}", m)).unwrap_or_default(),
        if has_db { " ENABLE_TOOL_SEARCH=false --mcp-config <path> --strict-mcp-config --allowedTools mcp__selekt" } else { "" },
    );
    let mut child = cmd.spawn().map_err(|e| format!("Failed to spawn claude: {}", e))?;

    let stdout = child.stdout.take().ok_or("Failed to capture stdout")?;
    let stderr = child.stderr.take();

    // Spawn a task to capture stderr concurrently
    let stderr_task = tokio::spawn(async move {
        if let Some(mut stderr) = stderr {
            use tokio::io::AsyncReadExt;
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf).await;
            buf
        } else {
            String::new()
        }
    });

    let reader = tokio::io::BufReader::new(stdout);

    use tokio::io::AsyncBufReadExt;
    let mut lines = reader.lines();

    let mut last_error: Option<String> = None;
    let app_db: tauri::State<'_, AppDb> = app.state();
    let mut cli_msg_idx = db_messages.last().map_or(0, |m| m.idx + 1) + 1; // +1 because user msg already persisted
    let mut last_tool_use_ids: Vec<String> = Vec::new();

    // Guards against the model narrating tool calls as raw `<function_calls>` XML
    // text (which happens when the MCP tools aren't available). The filter hides
    // that markup from the live stream; `assistant_text_full` accumulates the
    // complete turn text so we can parse and actually execute those tool calls.
    let mut xml_filter = ToolXmlFilter::default();
    let mut assistant_text_full = String::new();
    let mut streamed_any_text = false;

    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        if line.trim().is_empty() {
            continue;
        }

        log::debug!("[AI] Claude CLI stdout: {}", &line[..line.len().min(500)]);

        let json: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("[AI] Claude CLI non-JSON output: {} (parse err: {})", &line[..line.len().min(200)], e);
                continue;
            }
        };

        let event_type = json["type"].as_str().unwrap_or("");

        match event_type {
            "stream_event" => {
                // Partial streaming events (text_delta, thinking_delta, etc.)
                if let Some(delta) = json.get("event").and_then(|e| e.get("delta")) {
                    let delta_type = delta["type"].as_str().unwrap_or("");
                    match delta_type {
                        "text_delta" => {
                            if let Some(text) = delta["text"].as_str() {
                                streamed_any_text = true;
                                let visible = xml_filter.push(text);
                                if !visible.is_empty() {
                                    full_content.push_str(&visible);
                                    let _ = on_event.send(AiStreamEvent::Delta {
                                        content: visible,
                                    });
                                }
                            }
                        }
                        "thinking_delta" => {
                            let _ = on_event.send(AiStreamEvent::Thinking);
                        }
                        _ => {}
                    }
                }
            }

            "assistant" => {
                if let Some(content) = json["message"]["content"].as_array() {
                    let mut persist_blocks: Vec<(String, serde_json::Value)> = Vec::new();

                    for block in content {
                        match block["type"].as_str().unwrap_or("") {
                            "text" => {
                                if let Some(text) = block["text"].as_str() {
                                    if !text.is_empty() {
                                        assistant_text_full.push_str(text);
                                        // Persist and (as a fallback) display only the prose,
                                        // never the raw `<function_calls>` tool-call markup.
                                        let (prose, _) = strip_tool_call_xml(text);
                                        if !streamed_any_text && !prose.is_empty() {
                                            full_content.push_str(&prose);
                                            let _ = on_event.send(AiStreamEvent::Delta {
                                                content: prose.clone(),
                                            });
                                        }
                                        if !prose.trim().is_empty() {
                                            persist_blocks.push(("text".to_string(), serde_json::json!({"text": prose})));
                                        }
                                    }
                                }
                            }
                            "thinking" => {
                                let thinking = block["thinking"].as_str().unwrap_or("");
                                let sig = block["signature"].as_str().unwrap_or("");
                                if !thinking.is_empty() {
                                    persist_blocks.push(("thinking".to_string(), serde_json::json!({"thinking": thinking, "signature": sig})));
                                }
                            }
                            "tool_use" => {
                                let tool_name = block["name"].as_str().unwrap_or("unknown");
                                let clean_name = tool_name
                                    .strip_prefix("mcp__selekt__")
                                    .unwrap_or(tool_name);
                                let input_str = block["input"].to_string();
                                let tool_id = block["id"].as_str().unwrap_or("");
                                let _ = on_event.send(AiStreamEvent::ToolCall {
                                    name: clean_name.to_string(),
                                    input: input_str.clone(),
                                });
                                persist_blocks.push(("tool_use".to_string(), serde_json::json!({"id": tool_id, "name": clean_name, "input": block["input"]})));
                            }
                            "tool_result" => {
                                let tool_use_id = block["tool_use_id"].as_str().unwrap_or("");
                                let content_str = block["content"].as_str().map(|s| s.to_string()).unwrap_or_else(|| block["content"].to_string());
                                persist_blocks.push(("tool_result".to_string(), serde_json::json!({"toolUseId": tool_use_id, "content": content_str, "isError": block["is_error"].as_bool().unwrap_or(false)})));
                            }
                            _ => {}
                        }
                    }

                    // Drain tool results captured by the MCP server, match to tool_use IDs by position
                    if !session_id.is_empty() {
                        let captured = {
                            let convos = conversations.lock().await;
                            convos.get(connection_id).and_then(|ctx| {
                                ctx.tool_results.lock().ok().map(|mut buf| buf.drain(..).collect::<Vec<_>>())
                            }).unwrap_or_default()
                        };
                        if !captured.is_empty() {
                            last_tool_use_ids = persist_blocks.iter().filter_map(|(t, v)| {
                                if t == "tool_use" { v["id"].as_str().map(|s| s.to_string()) } else { None }
                            }).collect();
                            let tool_use_ids = &last_tool_use_ids;
                            let tr_blocks: Vec<(String, serde_json::Value)> = captured.iter().enumerate().map(|(i, tr)| {
                                let matched_id = tool_use_ids.get(i).map(|s| s.as_str()).unwrap_or("");
                                ("tool_result".to_string(), serde_json::json!({
                                    "toolUseId": matched_id,
                                    "name": tr.tool_name,
                                    "content": tr.content,
                                    "isError": tr.is_error
                                }))
                            }).collect();
                            persist_llm_message(&app_db, session_id, cli_msg_idx, "user", "", &tr_blocks);
                            cli_msg_idx += 1;
                        }
                    }

                    if !persist_blocks.is_empty() && !session_id.is_empty() {
                        persist_llm_message(&app_db, session_id, cli_msg_idx, "assistant", model_id, &persist_blocks);
                        cli_msg_idx += 1;
                    }
                }
            }

            "result" => {
                let subtype = json["subtype"].as_str().unwrap_or("");
                log::info!("[AI] Claude CLI result: subtype={}", subtype);
                if subtype == "error" {
                    let error_msg = json["error"]
                        .as_str()
                        .or_else(|| json["result"].as_str())
                        .unwrap_or("Unknown Claude CLI error")
                        .to_string();
                    log::error!("[AI] Claude CLI error result: {}", error_msg);
                    last_error = Some(error_msg);
                }
                if let Some(result_text) = json["result"].as_str() {
                    if !result_text.is_empty() && full_content.is_empty() {
                        let (prose, _) = strip_tool_call_xml(result_text);
                        full_content.push_str(&prose);
                    }
                }
                // Drain any remaining tool results
                if !session_id.is_empty() {
                    let captured = {
                        let convos = conversations.lock().await;
                        convos.get(connection_id).and_then(|ctx| {
                            ctx.tool_results.lock().ok().map(|mut buf| buf.drain(..).collect::<Vec<_>>())
                        }).unwrap_or_default()
                    };
                    if !captured.is_empty() {
                        let tr_blocks: Vec<(String, serde_json::Value)> = captured.iter().enumerate().map(|(i, tr)| {
                            let matched_id = last_tool_use_ids.get(i).map(|s| s.as_str()).unwrap_or("");
                            ("tool_result".to_string(), serde_json::json!({
                                "toolUseId": matched_id,
                                "name": tr.tool_name,
                                "content": tr.content,
                                "isError": tr.is_error
                            }))
                        }).collect();
                        persist_llm_message(&app_db, session_id, cli_msg_idx, "user", "", &tr_blocks);
                        cli_msg_idx += 1;
                    }
                }
            }

            "system" => {
                // system/init, system/api_retry, etc.
                let subtype = json["subtype"].as_str().unwrap_or("");
                if subtype == "api_retry" {
                    let _ = on_event.send(AiStreamEvent::Thinking);
                }
            }

            _ => {}
        }
    }

    // Flush any prose the streaming filter held back (partial-marker tail).
    let trailing = xml_filter.finish();
    if !trailing.is_empty() {
        full_content.push_str(&trailing);
        let _ = on_event.send(AiStreamEvent::Delta { content: trailing });
    }

    // Fallback: if the model narrated tool calls as `<function_calls>` XML text
    // (because the MCP tools weren't available to it), execute them here so they
    // render as real tool-call blocks with results instead of leaking as text.
    if has_db {
        let (_, text_tool_calls) = strip_tool_call_xml(&assistant_text_full);
        if !text_tool_calls.is_empty() {
            log::warn!(
                "[AI] Claude CLI narrated {} tool call(s) as text; executing directly (MCP tools were not used)",
                text_tool_calls.len()
            );
            let mut tu_blocks: Vec<(String, serde_json::Value)> = Vec::new();
            let mut tr_blocks: Vec<(String, serde_json::Value)> = Vec::new();
            for (i, (name, input)) in text_tool_calls.iter().enumerate() {
                let tool_id = format!("txt-{}-{}", cli_msg_idx, i);
                let _ = on_event.send(AiStreamEvent::ToolCall {
                    name: name.clone(),
                    input: input.to_string(),
                });
                let result = execute_tool(app, db, connection_id, name, input, on_event)
                    .await
                    .unwrap_or_else(|e| format!("Error: {}", e));
                let _ = on_event.send(AiStreamEvent::ToolResult {
                    name: name.clone(),
                    summary: truncate_utf8(&result, 200),
                });
                tu_blocks.push(("tool_use".to_string(), serde_json::json!({"id": tool_id, "name": name, "input": input})));
                tr_blocks.push(("tool_result".to_string(), serde_json::json!({"toolUseId": tool_id, "name": name, "content": truncate_utf8(&result, 2000), "isError": false})));
            }
            if !session_id.is_empty() {
                persist_llm_message(&app_db, session_id, cli_msg_idx, "assistant", model_id, &tu_blocks);
                cli_msg_idx += 1;
                persist_llm_message(&app_db, session_id, cli_msg_idx, "user", "", &tr_blocks);
            }
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_output = stderr_task.await.unwrap_or_default();

    // Clean up conversation registration
    if has_db {
        unregister_conversation(&conversations, connection_id).await;
    }

    if !stderr_output.is_empty() {
        log::warn!("[AI] Claude CLI stderr: {}", stderr_output);
    }

    if let Some(err) = last_error {
        return Err(err);
    }

    if !status.success() {
        let msg = if !stderr_output.is_empty() {
            format!(
                "Claude CLI exited with code {}: {}",
                status.code().unwrap_or(-1),
                stderr_output.trim()
            )
        } else {
            format!("Claude CLI exited with code {}. Check that claude is authenticated (run `claude auth status` in your terminal).", status.code().unwrap_or(-1))
        };
        return Err(msg);
    }

    Ok(())
}

/// Run a simple (non-streaming) Claude CLI call. Returns the text result.
async fn call_claude_cli_simple(
    system_prompt: &str,
    user_message: &str,
    model: Option<&str>,
) -> Result<String, String> {
    let claude_path = find_claude_binary()?;

    let mut cmd = tokio::process::Command::new(&claude_path);
    cmd.arg("-p")
        .arg(user_message)
        .arg("--system-prompt")
        .arg(system_prompt)
        .arg("--tools")
        .arg("")
        .arg("--output-format")
        .arg("json")
        .arg("--no-session-persistence");

    if let Some(m) = model {
        if !m.is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    let output = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to run claude: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Claude CLI error: {}", stderr));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    // Parse the JSON output to extract the result text
    let json: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|e| format!("Failed to parse Claude CLI output: {}", e))?;

    json["result"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "No result in Claude CLI output".to_string())
}

fn extract_sql_from_response(text: &str) -> Option<String> {
    let mut in_sql_block = false;
    let mut sql_lines = Vec::new();

    for line in text.lines() {
        if line.trim().starts_with("```sql") {
            in_sql_block = true;
            continue;
        }
        if in_sql_block && line.trim() == "```" {
            break;
        }
        if in_sql_block {
            sql_lines.push(line);
        }
    }

    if sql_lines.is_empty() {
        None
    } else {
        Some(sql_lines.join("\n"))
    }
}

// ─── Editor Completion Schema ───

#[tauri::command]
pub async fn get_completion_schema(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<std::collections::HashMap<String, Vec<String>>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_completion_schema(&c, &schema))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT c.table_name, c.column_name
                    FROM information_schema.columns c
                    JOIN information_schema.tables t
                        ON t.table_schema = c.table_schema AND t.table_name = c.table_name
                    WHERE c.table_schema = $1
                    ORDER BY c.table_name, c.ordinal_position
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;

            let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
            for row in &rows {
                let table: String = row.get(0);
                let column: String = row.get(1);
                map.entry(table).or_default().push(column);
            }
            Ok(map)
        }
    }
}

// ─── Schema Context for AI ───

/// Compact table listing for the main AI chat: table names, column names with
/// PK/FK annotations, and row estimates. The AI uses describe_table for details.
#[tauri::command]
pub async fn get_schema_context(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<String, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::get_schema_context(&c))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        n.nspname AS schema,
                        c.relname AS table_name,
                        c.relkind AS kind,
                        c.reltuples::bigint AS row_estimate,
                        (
                            SELECT string_agg(
                                a.attname
                                || ' ' || pg_catalog.format_type(a.atttypid, a.atttypmod)
                                || CASE WHEN pk.conkey IS NOT NULL AND a.attnum = ANY(pk.conkey) THEN ' PK' ELSE '' END
                                || COALESCE(
                                    (SELECT ' FK→' || nf.nspname || '.' || cf.relname || '.' || af.attname
                                     FROM pg_constraint fk
                                     JOIN pg_class cf ON cf.oid = fk.confrelid
                                     JOIN pg_namespace nf ON nf.oid = cf.relnamespace
                                     JOIN pg_attribute af ON af.attrelid = fk.confrelid AND af.attnum = fk.confkey[1]
                                     WHERE fk.conrelid = c.oid AND fk.contype = 'f'
                                       AND a.attnum = fk.conkey[1]
                                     LIMIT 1),
                                    ''
                                ),
                                ', '
                                ORDER BY a.attnum
                            )
                            FROM pg_attribute a
                            LEFT JOIN pg_constraint pk ON pk.conrelid = c.oid AND pk.contype = 'p'
                            WHERE a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
                        ) AS columns
                    FROM pg_class c
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                    WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
                      AND c.relkind IN ('r', 'v', 'm')
                    ORDER BY n.nspname, c.relname
                    "#,
                    &[],
                )
                .await
                .map_err(pg_err_str)?;

            let mut context = String::from("TABLES (use describe_table for full details):\n\n");
            for row in &rows {
                let schema: String = row.get(0);
                let table: String = row.get(1);
                let kind: i8 = row.get(2);
                let est: i64 = row.get(3);
                let columns: Option<String> = row.get(4);

                let kind_str = match kind as u8 as char {
                    'v' => " [view]",
                    'm' => " [matview]",
                    _ => "",
                };
                context.push_str(&format!(
                    "{}.{}{} (~{} rows)\n  {}\n\n",
                    schema,
                    table,
                    kind_str,
                    est,
                    columns.as_deref().unwrap_or("(no columns)"),
                ));
            }
            Ok(context)
        }
    }
}

/// Lightweight table listing: just schema.table (type, ~N rows) per line.
async fn get_table_listing(
    client: &tokio_postgres::Client,
    _active_schema: &str,
) -> Result<String, String> {
    let rows = client
        .query(
            r#"
            SELECT n.nspname, c.relname, c.relkind, c.reltuples::bigint
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
              AND c.relkind IN ('r', 'v', 'm')
            ORDER BY n.nspname, c.relname
            "#,
            &[],
        )
        .await
        .map_err(pg_err_str)?;

    let mut listing = String::new();
    for row in &rows {
        let schema: String = row.get(0);
        let table: String = row.get(1);
        let kind: i8 = row.get(2);
        let est: i64 = row.get(3);
        let kind_str = match kind as u8 as char {
            'v' => " [view]",
            'm' => " [matview]",
            _ => "",
        };
        listing.push_str(&format!("{}.{}{} (~{} rows)\n", schema, table, kind_str, est));
    }
    Ok(listing)
}

/// Combine a lightweight table listing with optional focused detail into a system prompt section.
fn build_lightweight_context(listing: &str, focused: Option<&str>) -> String {
    let mut ctx = format!(
        "TABLES IN DATABASE (use describe_table for column details):\n{}\n",
        listing.trim()
    );
    if let Some(detail) = focused {
        ctx.push_str(&format!(
            "\nACTIVE TABLE DETAIL (the table the user is currently viewing):\n{}\n",
            detail
        ));
    }
    ctx
}

/// Focused schema context: full DDL for a specific table + its FK-related tables.
/// Used by the NL filter where we know which table the user is on.
async fn get_focused_schema_context(
    client: &tokio_postgres::Client,
    schema: &str,
    table: &str,
) -> Result<String, String> {
    // Get the target table + all tables it references (outbound FKs) and that reference it (inbound FKs)
    let rows = client
        .query(
            r#"
            WITH target AS (
                SELECT c.oid, n.nspname, c.relname
                FROM pg_class c
                JOIN pg_namespace n ON n.oid = c.relnamespace
                WHERE n.nspname = $1 AND c.relname = $2
            ),
            related AS (
                -- outbound FKs: tables this table references
                SELECT DISTINCT cf.oid, nf.nspname, cf.relname
                FROM target t
                JOIN pg_constraint fk ON fk.conrelid = t.oid AND fk.contype = 'f'
                JOIN pg_class cf ON cf.oid = fk.confrelid
                JOIN pg_namespace nf ON nf.oid = cf.relnamespace
                UNION
                -- inbound FKs: tables that reference this table
                SELECT DISTINCT cr.oid, nr.nspname, cr.relname
                FROM target t
                JOIN pg_constraint fk ON fk.confrelid = t.oid AND fk.contype = 'f'
                JOIN pg_class cr ON cr.oid = fk.conrelid
                JOIN pg_namespace nr ON nr.oid = cr.relnamespace
                UNION
                -- the target table itself
                SELECT oid, nspname, relname FROM target
            )
            SELECT
                r.nspname AS table_schema,
                r.relname AS table_name,
                a.attname AS column_name,
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
                NOT a.attnotnull AS nullable,
                pg_get_expr(ad.adbin, ad.adrelid) AS col_default,
                CASE WHEN pk.conkey IS NOT NULL AND a.attnum = ANY(pk.conkey) THEN true ELSE false END AS is_pk,
                (
                    SELECT nf.nspname || '.' || cf.relname || '.' || af.attname
                    FROM pg_constraint fk
                    JOIN pg_class cf ON cf.oid = fk.confrelid
                    JOIN pg_namespace nf ON nf.oid = cf.relnamespace
                    JOIN pg_attribute af ON af.attrelid = fk.confrelid AND af.attnum = fk.confkey[1]
                    WHERE fk.conrelid = r.oid AND fk.contype = 'f' AND a.attnum = fk.conkey[1]
                    LIMIT 1
                ) AS fk_ref
            FROM related r
            JOIN pg_attribute a ON a.attrelid = r.oid AND a.attnum > 0 AND NOT a.attisdropped
            LEFT JOIN pg_constraint pk ON pk.conrelid = r.oid AND pk.contype = 'p'
            LEFT JOIN pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum
            ORDER BY
                CASE WHEN r.nspname = $1 AND r.relname = $2 THEN 0 ELSE 1 END,
                r.nspname, r.relname, a.attnum
            "#,
            &[&schema, &table],
        )
        .await
        .map_err(pg_err_str)?;

    let mut context = String::new();
    let mut current_table = String::new();

    for row in &rows {
        let s: String = row.get(0);
        let t: String = row.get(1);
        let col: String = row.get(2);
        let dtype: String = row.get(3);
        let nullable: bool = row.get(4);
        let default: Option<String> = row.get(5);
        let is_pk: bool = row.get(6);
        let fk_ref: Option<String> = row.get(7);

        let full = format!("{}.{}", s, t);
        if full != current_table {
            if !current_table.is_empty() {
                context.push_str(")\n\n");
            }
            let marker = if s == schema && t == table { " ← CURRENT TABLE" } else { "" };
            context.push_str(&format!("TABLE {}{} (\n", full, marker));
            current_table = full;
        }

        let null_str = if nullable { "NULL" } else { "NOT NULL" };
        let pk_str = if is_pk { " PRIMARY KEY" } else { "" };
        let fk_str = fk_ref.map(|r| format!(" FK→{}", r)).unwrap_or_default();
        let def_str = default.map(|d| format!(" DEFAULT {}", d)).unwrap_or_default();
        context.push_str(&format!(
            "  {} {} {}{}{}{}\n",
            col, dtype, null_str, pk_str, fk_str, def_str
        ));
    }

    if !current_table.is_empty() {
        context.push_str(")\n");
    }

    Ok(context)
}

// ── Chat persistence commands ──────────────────────────────────────────

#[tauri::command]
pub async fn chat_create_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::new_v4().to_string();
    app_db.create_session(&id, &connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_active_session(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Option<crate::app_db::ChatSession>, String> {
    app_db.get_active_session(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_list_sessions(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ChatSession>, String> {
    app_db.list_sessions(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_archive_session(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<(), String> {
    app_db.archive_session(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_delete_session(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<(), String> {
    app_db.delete_session(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_update_session_title(
    app_db: State<'_, AppDb>,
    session_id: String,
    title: String,
) -> Result<(), String> {
    app_db.update_session_title(&session_id, &title).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_get_messages(
    app_db: State<'_, AppDb>,
    session_id: String,
) -> Result<Vec<LlmMessageWithContents>, String> {
    app_db.load_thread_messages(&session_id).map_err(|e| e.to_string())
}

// ─── Server Activity ───

#[tauri::command]
pub async fn get_server_activity(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<ServerActivity>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    if matches!(&conn, DbConn::Sqlite(_)) {
        return Ok(vec![]);
    }

    let client = match conn { DbConn::Postgres(c) => c, _ => unreachable!() };

    let rows = client
        .query(
            r#"
            SELECT
                sa.pid,
                sa.datname,
                sa.usename,
                sa.application_name,
                sa.client_addr::text,
                sa.state,
                sa.wait_event_type,
                sa.wait_event,
                sa.query,
                sa.query_start::text,
                sa.state_change::text,
                sa.backend_start::text,
                CASE
                    WHEN sa.state = 'active' AND sa.query_start IS NOT NULL
                    THEN EXTRACT(EPOCH FROM (now() - sa.query_start))::bigint * 1000
                    ELSE NULL
                END AS duration_ms,
                sa.backend_type
            FROM pg_stat_activity sa
            WHERE sa.pid != pg_backend_pid()
            ORDER BY
                CASE sa.state WHEN 'active' THEN 0 WHEN 'idle in transaction' THEN 1 ELSE 2 END,
                sa.query_start DESC NULLS LAST
            "#,
            &[],
        )
        .await
        .map_err(pg_err_str)?;

    Ok(rows
        .iter()
        .map(|r| ServerActivity {
            pid: r.get(0),
            database: r.get(1),
            user: r.get(2),
            application_name: r.get(3),
            client_addr: r.get(4),
            state: r.get(5),
            wait_event_type: r.get(6),
            wait_event: r.get(7),
            query: r.get(8),
            query_start: r.get(9),
            state_change: r.get(10),
            backend_start: r.get(11),
            duration_ms: r.get(12),
            backend_type: r.get(13),
        })
        .collect())
}

#[tauri::command]
pub async fn cancel_backend(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    pid: i32,
) -> Result<bool, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)
        .map_err(|_| "cancel_backend is only supported for PostgreSQL connections".to_string())?;
    drop(manager);

    let row = client
        .query_one("SELECT pg_cancel_backend($1)", &[&pid])
        .await
        .map_err(pg_err_str)?;

    let result: bool = row.get(0);
    Ok(result)
}

#[tauri::command]
pub async fn terminate_backend(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    pid: i32,
) -> Result<bool, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)
        .map_err(|_| "terminate_backend is only supported for PostgreSQL connections".to_string())?;
    drop(manager);

    let row = client
        .query_one("SELECT pg_terminate_backend($1)", &[&pid])
        .await
        .map_err(pg_err_str)?;

    let result: bool = row.get(0);
    Ok(result)
}

// ─── AI Natural-Language Filter ───

fn build_filter_system_prompt(schema: &str, table: &str, schema_context: &str, is_sqlite: bool) -> String {
    let db_name = if is_sqlite { "SQLite" } else { "PostgreSQL" };
    let table_ref = if is_sqlite {
        format!("\"{}\"", table)
    } else {
        format!("\"{}\".\"{}\"", schema, table)
    };
    let select_star = if is_sqlite {
        format!("\"{}\".*", table)
    } else {
        format!("\"{}\".\"{}\".*", schema, table)
    };
    let query_rules = if is_sqlite {
        format!(
            "QUERY RULES:\n\
             - Always SELECT {select_star} so the grid columns stay the same.\n\
             - You may JOIN other tables if the user's intent requires cross-table logic.\n\
             - Use LIKE for text matching (SQLite LIKE is case-insensitive for ASCII). \
               Do NOT use ILIKE — it does not exist in SQLite.\n\
             - Handle relative dates with SQLite date functions: date('now'), datetime('now'), \
               date('now', '-7 days'), strftime('%Y-%m-%d', ...).\n\
             - \"this month\" = date >= date('now', 'start of month'). \
               \"last 7 days\" = date >= date('now', '-7 days').\n\
             - Do NOT use LIMIT or ORDER BY — the app handles those.\n\
             - Do NOT use schema-qualified table names like \"main\".\"table\" — just use \"table\".\n\
             - Do NOT use PostgreSQL syntax: no ::type casts, no INTERVAL, no ILIKE, no date_trunc.",
        )
    } else {
        format!(
            "QUERY RULES:\n\
             - Always SELECT {select_star} so the grid columns stay the same.\n\
             - You may JOIN other tables if the user's intent requires cross-table logic.\n\
             - Prefer ILIKE for text matching unless the user asks for exact match.\n\
             - Handle relative dates: CURRENT_DATE, CURRENT_TIMESTAMP, date_trunc, intervals.\n\
             - \"this month\" = since first day of current month. \"last 7 days\" = >= CURRENT_DATE - INTERVAL '7 days'.\n\
             - Do NOT use LIMIT or ORDER BY — the app handles those.",
        )
    };
    format!(
        "You are a {db_name} filter resolver. The user is browsing a data grid for the table \
         {table_ref} and has typed a natural-language filter.\n\n\
         YOUR GOAL: produce a SELECT query that returns matching rows from {table_ref}.\n\n\
         TOOLS — use them to investigate before writing the final query:\n\
         - run_readonly_query: sample data, check distinct values, verify column contents. \
           Use this when you're unsure about values, formats, or relationships.\n\
         - describe_table: get column names, types, PKs, indexes, FKs for any table.\n\
         - list_tables: see all tables in a schema to find related tables for JOINs.\n\n\
         WHEN READY, call resolve_filter with your final query. This is required.\n\n\
         {query_rules}\n\n\
         WORKFLOW:\n\
         1. If the schema context below gives you enough info, call resolve_filter immediately.\n\
         2. If you need to check column values, relationships, or table structure, investigate \
            with run_readonly_query / describe_table / list_tables first.\n\
         3. Always call resolve_filter at the end. Never respond with plain text.\n\n\
         DATABASE SCHEMA:\n{schema_context}",
    )
}

const FILTER_TOOLS_OPENAI: &str = r#"[
  {"type":"function","function":{"name":"run_readonly_query","description":"Run a read-only SELECT query to sample data, check values, or verify assumptions. Returns up to 20 rows. Use to investigate before writing the final filter query.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}}},
  {"type":"function","function":{"name":"describe_table","description":"Get column names, types, nullability, PKs, indexes, and foreign keys for a table.","parameters":{"type":"object","properties":{"schema":{"type":"string","default":"public"},"table":{"type":"string"}},"required":["table"]}}},
  {"type":"function","function":{"name":"list_tables","description":"List all tables and views in a schema with estimated row counts.","parameters":{"type":"object","properties":{"schema":{"type":"string","default":"public"}},"required":[]}}},
  {"type":"function","function":{"name":"resolve_filter","description":"Return the final filter query. MUST be called exactly once to deliver the result.","parameters":{"type":"object","properties":{"sql":{"type":"string","description":"Complete SELECT query returning matching rows"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"]}}}
]"#;

const FILTER_TOOLS_ANTHROPIC: &str = r#"[
  {"name":"run_readonly_query","description":"Run a read-only SELECT query to sample data, check values, or verify assumptions. Returns up to 20 rows.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"The SELECT query to execute"}},"required":["sql"]}},
  {"name":"describe_table","description":"Get column names, types, nullability, PKs, indexes, and foreign keys for a table.","input_schema":{"type":"object","properties":{"schema":{"type":"string","default":"public"},"table":{"type":"string"}},"required":["table"]}},
  {"name":"list_tables","description":"List all tables and views in a schema with estimated row counts.","input_schema":{"type":"object","properties":{"schema":{"type":"string","default":"public"}},"required":[]}},
  {"name":"resolve_filter","description":"Return the final filter query. MUST be called exactly once to deliver the result.","input_schema":{"type":"object","properties":{"sql":{"type":"string","description":"Complete SELECT query returning matching rows"},"explanation":{"type":"string","description":"One sentence explaining what the query does"}},"required":["sql","explanation"]}}
]"#;

async fn execute_filter_tool(
    db: &SharedDbManager,
    connection_id: &str,
    tool_name: &str,
    tool_input: &serde_json::Value,
) -> Result<String, String> {
    let is_sqlite = {
        let manager = db.lock().await;
        matches!(manager.get_conn(connection_id)?, DbConn::Sqlite(_))
    };

    match tool_name {
        "run_readonly_query" => {
            let sql = tool_input["sql"].as_str().ok_or("Missing sql")?;

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let sql_owned = sql.to_string();
                    let result = tokio::task::spawn_blocking(move || crate::sqlite::execute_query(&c, &sql_owned))
                        .await.map_err(|e| e.to_string())?;
                    return match result {
                        Ok(qr) => {
                            let mut out = String::new();
                            if !qr.columns.is_empty() {
                                out.push_str(&qr.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(" | "));
                                out.push('\n');
                            }
                            for row in qr.rows.iter().take(20) {
                                out.push_str(&row.iter().map(|v| v.as_deref().unwrap_or("NULL")).collect::<Vec<_>>().join(" | "));
                                out.push('\n');
                            }
                            Ok(out)
                        }
                        Err(e) => Ok(format!("Query error: {}", e)),
                    };
                }
            }

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            client.execute("BEGIN READ ONLY", &[]).await.map_err(pg_err_str)?;
            client.execute("SET LOCAL statement_timeout = '5s'", &[]).await.ok();
            let result = client.query(sql, &[]).await;
            client.execute("ROLLBACK", &[]).await.ok();
            match result {
                Ok(rows) => format_query_rows(&rows, 20),
                Err(e) => Ok(format!("Query error: {}", e)),
            }
        }
        "describe_table" => {
            let table = tool_input["table"].as_str().ok_or("Missing table")?;

            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let t = table.to_string();
                    return tokio::task::spawn_blocking(move || crate::sqlite::get_focused_schema_context(&c, "main", &t))
                        .await.map_err(|e| e.to_string())?;
                }
            }

            let schema = tool_input["schema"].as_str().unwrap_or("public");
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);

            let col_sql = format!(
                "SELECT c.column_name, c.data_type, c.is_nullable, c.column_default \
                 FROM information_schema.columns c \
                 WHERE c.table_schema = '{s}' AND c.table_name = '{t}' \
                 ORDER BY c.ordinal_position",
                s = schema.replace('\'', "''"), t = table.replace('\'', "''")
            );
            let col_rows = client.query(&col_sql, &[]).await.map_err(pg_err_str)?;
            let mut out = format!("Table {}.{}:\n\nColumns:\n", schema, table);
            for row in &col_rows {
                let name: String = row.get(0);
                let dtype: String = row.get(1);
                let nullable: String = row.get(2);
                let default: Option<String> = row.get(3);
                out.push_str(&format!("  {} {} {}{}\n", name, dtype,
                    if nullable == "YES" { "NULL" } else { "NOT NULL" },
                    default.map(|d| format!(" DEFAULT {}", d)).unwrap_or_default()
                ));
            }

            let fk_sql = format!(
                "SELECT conname, pg_get_constraintdef(oid) FROM pg_constraint \
                 WHERE conrelid = '{s}.{t}'::regclass AND contype = 'f'",
                s = schema.replace('\'', "''"), t = table.replace('\'', "''")
            );
            if let Ok(fk_rows) = client.query(&fk_sql, &[]).await {
                if !fk_rows.is_empty() {
                    out.push_str("\nForeign keys:\n");
                    for row in &fk_rows {
                        let name: String = row.get(0);
                        let def: String = row.get(1);
                        out.push_str(&format!("  {} — {}\n", name, def));
                    }
                }
            }
            Ok(out)
        }
        "list_tables" => {
            if is_sqlite {
                let manager = db.lock().await;
                let conn = manager.get_conn(connection_id)?;
                drop(manager);
                if let DbConn::Sqlite(c) = conn {
                    let tables = tokio::task::spawn_blocking(move || crate::sqlite::get_tables(&c, "main"))
                        .await.map_err(|e| e.to_string())??;
                    let mut out = String::from("Tables:\n");
                    for t in &tables {
                        out.push_str(&format!("  {} ({}, ~{} rows)\n", t.name,
                            if t.table_type == "VIEW" { "view" } else { "table" },
                            t.row_count_estimate.unwrap_or(0)));
                    }
                    return Ok(out);
                }
            }

            let schema = tool_input["schema"].as_str().unwrap_or("public");
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let sql = format!(
                "SELECT c.relname, \
                 CASE c.relkind WHEN 'r' THEN 'table' WHEN 'v' THEN 'view' WHEN 'm' THEN 'matview' ELSE c.relkind::text END, \
                 c.reltuples::bigint \
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = '{}' AND c.relkind IN ('r','v','m') ORDER BY c.relname",
                schema.replace('\'', "''")
            );
            let rows = client.query(&sql, &[]).await.map_err(pg_err_str)?;
            let mut out = String::from("Tables:\n");
            for row in &rows {
                let name: String = row.get(0);
                let kind: String = row.get(1);
                let est: i64 = row.get(2);
                out.push_str(&format!("  {} ({}, ~{} rows)\n", name, kind, est));
            }
            Ok(out)
        }
        _ => Err(format!("Unknown filter tool: {}", tool_name)),
    }
}

/// Try to parse a string as a valid SQL WHERE-clause expression using the
/// PostgreSQL dialect.  Returns `true` when `sqlparser` can parse
/// `SELECT 1 WHERE <input>` without errors — meaning it's valid SQL, not
/// natural language.
#[tauri::command]
pub fn is_sql_where_clause(input: String) -> bool {
    use sqlparser::dialect::{GenericDialect, PostgreSqlDialect};
    use sqlparser::parser::Parser;

    let trimmed = input.trim();
    if trimmed.is_empty() {
        return false;
    }
    let test = format!("SELECT 1 WHERE {}", trimmed);
    Parser::parse_sql(&PostgreSqlDialect {}, &test).is_ok()
        || Parser::parse_sql(&GenericDialect {}, &test).is_ok()
}

#[tauri::command]
pub async fn ai_resolve_filter(
    db: State<'_, SharedDbManager>,
    request: AiFilterRequest,
) -> Result<AiFilterResponse, String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let conn_id = &request.connection_id;

    // Build focused context: just this table + FK neighbors (not the full DB schema)
    let focused_context = {
        let manager = db.lock().await;
        let conn = manager.get_conn(conn_id)?;
        drop(manager);
        match conn {
            DbConn::Sqlite(c) => {
                let s = request.schema.clone();
                let t = request.table.clone();
                tokio::task::spawn_blocking(move || crate::sqlite::get_focused_schema_context(&c, &s, &t))
                    .await.map_err(|e| e.to_string())??
            }
            DbConn::Postgres(client) => get_focused_schema_context(&client, &request.schema, &request.table).await?,
        }
    };

    let is_sqlite = {
        let manager = db.lock().await;
        matches!(manager.get_conn(conn_id)?, DbConn::Sqlite(_))
    };
    let system_prompt = build_filter_system_prompt(&request.schema, &request.table, &focused_context, is_sqlite);
    let user_message = if is_sqlite {
        format!("Table: \"{}\".\nFilter: {}", request.table, request.natural_language)
    } else {
        format!("Table: \"{}\".\"{}\".\nFilter: {}", request.schema, request.table, request.natural_language)
    };
    let max_rounds = 6;

    match request.provider.as_str() {
        "anthropic" => {
            let model = request.model.as_deref().unwrap_or("claude-haiku-4-5");
            let tools: serde_json::Value = serde_json::from_str(FILTER_TOOLS_ANTHROPIC).unwrap();
            let mut messages = vec![serde_json::json!({"role": "user", "content": user_message})];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "model": model,
                    "max_tokens": 2048,
                    "system": system_prompt,
                    "tools": tools,
                    "messages": messages
                });
                let resp = http
                    .post("https://api.anthropic.com/v1/messages")
                    .header("x-api-key", &request.api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Anthropic API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let content = json["content"].as_array().cloned().unwrap_or_default();
                let stop_reason = json["stop_reason"].as_str().unwrap_or("");

                // Check for resolve_filter in tool_use blocks
                let mut tool_results: Vec<serde_json::Value> = Vec::new();
                let mut resolved: Option<AiFilterResponse> = None;

                for block in &content {
                    if block["type"] == "tool_use" {
                        let name = block["name"].as_str().unwrap_or("");
                        let input = &block["input"];
                        let id = block["id"].as_str().unwrap_or("");

                        if name == "resolve_filter" {
                            resolved = Some(AiFilterResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                            tool_results.push(serde_json::json!({
                                "type": "tool_result",
                                "tool_use_id": id,
                                "content": "Filter resolved."
                            }));
                        } else {
                            let result = execute_filter_tool(&db, conn_id, name, input).await
                                .unwrap_or_else(|e| format!("Error: {}", e));
                            tool_results.push(serde_json::json!({
                                "type": "tool_result",
                                "tool_use_id": id,
                                "content": truncate_utf8(&result, 4000)
                            }));
                        }
                    }
                }

                if let Some(result) = resolved {
                    return Ok(result);
                }

                messages.push(serde_json::json!({"role": "assistant", "content": content}));

                if stop_reason == "tool_use" && !tool_results.is_empty() {
                    messages.push(serde_json::json!({"role": "user", "content": tool_results}));
                } else {
                    // Model stopped without calling resolve_filter — try to extract from text
                    let text_content: String = content.iter()
                        .filter_map(|b| b["text"].as_str())
                        .collect::<Vec<_>>().join("");
                    return parse_filter_fallback(&text_content);
                }
            }

            // Final forced attempt: ask model to call resolve_filter with what it has
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 2048,
                "system": system_prompt,
                "tools": tools,
                "tool_choice": {"type": "tool", "name": "resolve_filter"},
                "messages": messages
            });
            if let Ok(resp) = http
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", &request.api_key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(&body)
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    for block in json["content"].as_array().unwrap_or(&vec![]) {
                        if block["type"] == "tool_use" && block["name"] == "resolve_filter" {
                            return Ok(AiFilterResponse {
                                sql: block["input"]["sql"].as_str().unwrap_or("").to_string(),
                                explanation: block["input"]["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                }
            }
            Err("Filter resolution exceeded maximum rounds".to_string())
        }

        "gemini" => {
            let model = request.model.as_deref().unwrap_or("gemini-2.5-flash");
            let tools = openai_tools_to_gemini(FILTER_TOOLS_OPENAI);
            let mut contents = vec![serde_json::json!({"role": "user", "parts": [{"text": user_message}]})];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "contents": contents,
                    "systemInstruction": {"parts": [{"text": system_prompt}]},
                    "tools": tools,
                    "generationConfig": {"temperature": 0.2, "maxOutputTokens": 2048}
                });
                let url = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                    model, request.api_key
                );
                let resp = http
                    .post(&url)
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("Gemini API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let parts = json["candidates"][0]["content"]["parts"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();

                let mut function_calls: Vec<(String, serde_json::Value)> = Vec::new();
                let mut text_content = String::new();
                let mut resolved: Option<AiFilterResponse> = None;

                for part in &parts {
                    if let Some(t) = part["text"].as_str() {
                        text_content.push_str(t);
                    }
                    if let Some(fc) = part.get("functionCall") {
                        let name = fc["name"].as_str().unwrap_or("");
                        let args = &fc["args"];
                        if name == "resolve_filter" {
                            resolved = Some(AiFilterResponse {
                                sql: args["sql"].as_str().unwrap_or("").to_string(),
                                explanation: args["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        } else {
                            function_calls.push((name.to_string(), args.clone()));
                        }
                    }
                }

                if let Some(result) = resolved {
                    return Ok(result);
                }

                contents.push(serde_json::json!({"role": "model", "parts": parts}));

                if !function_calls.is_empty() {
                    let mut response_parts: Vec<serde_json::Value> = Vec::new();
                    for (name, args) in &function_calls {
                        let result = execute_filter_tool(&db, conn_id, &name, &args)
                            .await
                            .unwrap_or_else(|e| format!("Error: {}", e));
                        response_parts.push(serde_json::json!({
                            "functionResponse": {
                                "name": name,
                                "response": {"content": truncate_utf8(&result, 4000)}
                            }
                        }));
                    }
                    contents.push(serde_json::json!({"role": "user", "parts": response_parts}));
                } else {
                    return parse_filter_fallback(&text_content);
                }
            }

            let body = serde_json::json!({
                "contents": contents,
                "systemInstruction": {"parts": [{"text": system_prompt}]},
                "tools": tools,
                "toolConfig": {
                    "functionCallingConfig": {
                        "mode": "ANY",
                        "allowedFunctionNames": ["resolve_filter"]
                    }
                },
                "generationConfig": {"temperature": 0.2, "maxOutputTokens": 2048}
            });
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model, request.api_key
            );
            if let Ok(resp) = http.post(&url).json(&body).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(parts) = json["candidates"][0]["content"]["parts"].as_array() {
                        for part in parts {
                            if let Some(fc) = part.get("functionCall") {
                                if fc["name"].as_str() == Some("resolve_filter") {
                                    return Ok(AiFilterResponse {
                                        sql: fc["args"]["sql"].as_str().unwrap_or("").to_string(),
                                        explanation: fc["args"]["explanation"].as_str().unwrap_or("").to_string(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
            Err("Filter resolution exceeded maximum rounds".to_string())
        }

        "ollama" => {
            let base = request.base_url.as_deref().unwrap_or("http://localhost:11434");
            let model = request.model.as_deref().unwrap_or("llama3");
            let body = serde_json::json!({
                "model": model,
                "stream": false,
                "messages": [
                    {"role": "system", "content": format!(
                        "{}\n\nIMPORTANT: You cannot use tools. Return ONLY a JSON object with \
                         \"sql\" and \"explanation\" fields. No markdown, no code fences.",
                        system_prompt
                    )},
                    {"role": "user", "content": user_message}
                ]
            });
            let resp = http
                .post(format!("{}/api/chat", base))
                .json(&body)
                .send()
                .await
                .map_err(|e| format!("Request failed: {}", e))?;
            let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;
            let text = json["message"]["content"].as_str().unwrap_or("");
            parse_filter_fallback(text)
        }

        "claude-cli" => {
            let claude_path = find_claude_binary()?;
            let prompt = format!(
                "{}\n\nRespond with ONLY a JSON object containing \"sql\" (the full SELECT query) \
                 and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
                user_message
            );

            let mut cmd = tokio::process::Command::new(&claude_path);
            cmd.arg("-p")
                .arg(&prompt)
                .arg("--system-prompt")
                .arg(&system_prompt)
                .arg("--tools")
                .arg("")
                .arg("--output-format")
                .arg("json")
                .arg("--no-session-persistence")
                .arg("--json-schema")
                .arg(r#"{"type":"object","properties":{"sql":{"type":"string"},"explanation":{"type":"string"}},"required":["sql","explanation"]}"#);

            if let Some(ref m) = request.model {
                if !m.is_empty() {
                    cmd.arg("--model").arg(m);
                }
            }

            let output = cmd
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .output()
                .await
                .map_err(|e| format!("Failed to run claude: {}", e))?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(format!("Claude CLI error: {}", stderr));
            }

            let stdout = String::from_utf8_lossy(&output.stdout);
            let json: serde_json::Value = serde_json::from_str(&stdout)
                .map_err(|e| format!("Failed to parse Claude CLI output: {}", e))?;

            if let Some(structured) = json.get("structured_output") {
                return Ok(AiFilterResponse {
                    sql: structured["sql"].as_str().unwrap_or("").to_string(),
                    explanation: structured["explanation"].as_str().unwrap_or("").to_string(),
                });
            }

            if let Some(result_text) = json["result"].as_str() {
                return parse_filter_fallback(result_text);
            }

            Err("No result from Claude CLI".to_string())
        }

        _ => {
            // OpenAI / OpenAI-compatible
            let base = request.base_url.as_deref().unwrap_or("https://api.openai.com/v1");
            let model = request.model.as_deref().unwrap_or("gpt-4o-mini");
            let tools: serde_json::Value = serde_json::from_str(FILTER_TOOLS_OPENAI).unwrap();
            let mut messages = vec![
                serde_json::json!({"role": "system", "content": system_prompt}),
                serde_json::json!({"role": "user", "content": user_message}),
            ];

            for _round in 0..max_rounds {
                let body = serde_json::json!({
                    "model": model,
                    "messages": messages,
                    "tools": tools,
                    "temperature": 0.2
                });
                let resp = http
                    .post(format!("{}/chat/completions", base))
                    .header("Authorization", format!("Bearer {}", request.api_key))
                    .json(&body)
                    .send()
                    .await
                    .map_err(|e| format!("Request failed: {}", e))?;
                if !resp.status().is_success() {
                    let text = resp.text().await.unwrap_or_default();
                    return Err(format!("OpenAI API error: {}", text));
                }
                let json: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {}", e))?;

                let choice = &json["choices"][0];
                let message = &choice["message"];
                let finish_reason = choice["finish_reason"].as_str().unwrap_or("");

                messages.push(message.clone());

                if let Some(tool_calls) = message["tool_calls"].as_array() {
                    let mut resolved: Option<AiFilterResponse> = None;

                    for tc in tool_calls {
                        let name = tc["function"]["name"].as_str().unwrap_or("");
                        let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
                        let id = tc["id"].as_str().unwrap_or("");
                        let input: serde_json::Value = serde_json::from_str(args_str)
                            .unwrap_or_else(|_| serde_json::json!({}));

                        if name == "resolve_filter" {
                            resolved = Some(AiFilterResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                            messages.push(serde_json::json!({
                                "role": "tool",
                                "tool_call_id": id,
                                "content": "Filter resolved."
                            }));
                        } else {
                            let result = execute_filter_tool(&db, conn_id, name, &input).await
                                .unwrap_or_else(|e| format!("Error: {}", e));
                            messages.push(serde_json::json!({
                                "role": "tool",
                                "tool_call_id": id,
                                "content": truncate_utf8(&result, 4000)
                            }));
                        }
                    }

                    if let Some(result) = resolved {
                        return Ok(result);
                    }
                } else if finish_reason != "tool_calls" {
                    let text = message["content"].as_str().unwrap_or("");
                    return parse_filter_fallback(text);
                }
            }

            // Final forced attempt: ask model to call resolve_filter with what it has
            let body = serde_json::json!({
                "model": model,
                "messages": messages,
                "tools": tools,
                "tool_choice": {"type": "function", "function": {"name": "resolve_filter"}},
                "temperature": 0.2
            });
            if let Ok(resp) = http
                .post(format!("{}/chat/completions", base))
                .header("Authorization", format!("Bearer {}", request.api_key))
                .json(&body)
                .send()
                .await
            {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    if let Some(tc) = json["choices"][0]["message"]["tool_calls"].as_array().and_then(|a| a.first()) {
                        if let Ok(input) = serde_json::from_str::<serde_json::Value>(
                            tc["function"]["arguments"].as_str().unwrap_or("{}")
                        ) {
                            return Ok(AiFilterResponse {
                                sql: input["sql"].as_str().unwrap_or("").to_string(),
                                explanation: input["explanation"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                }
            }
            Err("Filter resolution exceeded maximum rounds".to_string())
        }
    }
}

fn parse_filter_fallback(text: &str) -> Result<AiFilterResponse, String> {
    let cleaned = text.trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    if let Ok(resp) = serde_json::from_str::<AiFilterResponse>(cleaned) {
        return Ok(resp);
    }
    if let Some(sql) = extract_sql_from_response(text) {
        return Ok(AiFilterResponse {
            sql,
            explanation: "Resolved from natural language".to_string(),
        });
    }
    Err(format!("Failed to parse filter response: {}", &text[..text.len().min(300)]))
}

// ─── Data Export ───

#[tauri::command]
pub async fn export_query_results(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
    format: String,
    delimiter: Option<String>,
    include_header: Option<bool>,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    let (columns, all_rows) = match conn {
        DbConn::Sqlite(c) => {
            let sql_clone = sql.clone();
            tokio::task::spawn_blocking(move || crate::sqlite::export_rows(&c, &sql_clone))
                .await.map_err(|e| e.to_string())??
        }
        DbConn::Postgres(client) => {
            let rows = client.query(&sql, &[]).await.map_err(pg_err_str)?;
            if rows.is_empty() {
                return Err("Query returned no rows to export".to_string());
            }
            let columns: Vec<String> = rows[0].columns().iter().map(|c| c.name().to_string()).collect();
            let all_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|row| {
                    row.columns()
                        .iter()
                        .enumerate()
                        .map(|(i, col)| extract_cell(row, i, col).unwrap_or_default())
                        .collect()
                })
                .collect();
            (columns, all_rows)
        }
    };

    let (content, ext, filter_name) = match format.as_str() {
        "json" => {
            let json_rows: Vec<serde_json::Value> = all_rows
                .iter()
                .map(|row| {
                    let mut obj = serde_json::Map::new();
                    for (i, col) in columns.iter().enumerate() {
                        obj.insert(col.clone(), serde_json::Value::String(row[i].clone()));
                    }
                    serde_json::Value::Object(obj)
                })
                .collect();
            let content = serde_json::to_string_pretty(&json_rows).map_err(|e| e.to_string())?;
            (content, "json", "JSON")
        }
        "sql" => {
            let col_list = columns.iter()
                .map(|c| format!("\"{}\"", c.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(", ");
            let table_name = sql.trim()
                .split_whitespace()
                .skip_while(|w| w.to_uppercase() != "FROM")
                .nth(1)
                .unwrap_or("table_name");
            let mut inserts = String::new();
            for row in &all_rows {
                let values: Vec<String> = row.iter().map(|v| {
                    if v == "NULL" || v.is_empty() {
                        "NULL".to_string()
                    } else {
                        format!("'{}'", v.replace('\'', "''"))
                    }
                }).collect();
                inserts.push_str(&format!(
                    "INSERT INTO {} ({}) VALUES ({});\n",
                    table_name, col_list, values.join(", ")
                ));
            }
            (inserts, "sql", "SQL")
        }
        _ => {
            let delim = delimiter.as_deref().unwrap_or(",");
            let header = include_header.unwrap_or(true);
            let mut csv = String::new();
            if header {
                csv.push_str(&columns.join(delim));
                csv.push('\n');
            }
            for row in &all_rows {
                let line: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v.contains(delim) || v.contains('"') || v.contains('\n') || v.contains('\r') {
                            format!("\"{}\"", v.replace('"', "\"\""))
                        } else {
                            v.clone()
                        }
                    })
                    .collect();
                csv.push_str(&line.join(delim));
                csv.push('\n');
            }
            let ext = if delim == "\t" { "tsv" } else { "csv" };
            (csv, ext, "CSV")
        }
    };

    let file_path = app
        .dialog()
        .file()
        .set_title(&format!("Export as {}", filter_name))
        .add_filter(filter_name, &[ext])
        .set_file_name(&format!("export.{}", ext))
        .blocking_save_file();

    match file_path {
        Some(path) => {
            std::fs::write(path.as_path().unwrap(), &content).map_err(|e| e.to_string())?;
            Ok(format!("Exported {} rows as {} ({} bytes)", all_rows.len(), filter_name, content.len()))
        }
        None => Ok("Export cancelled by user".to_string()),
    }
}

// ── Schema Objects (Triggers, Sequences, Enums, Extensions) ───────────

#[tauri::command]
pub async fn get_triggers(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<crate::types::TriggerInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || {
                let db = c.lock().map_err(|e| e.to_string())?;
                let mut stmt = db
                    .prepare("SELECT name, tbl_name, sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok(crate::types::TriggerInfo {
                            name: row.get(0)?,
                            table_name: row.get(1)?,
                            event: "".to_string(),
                            timing: "".to_string(),
                            definition: row.get::<_, String>(2).unwrap_or_default(),
                        })
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        t.tgname AS name,
                        c.relname AS table_name,
                        em.text AS event,
                        CASE t.tgtype & 66
                            WHEN 2 THEN 'BEFORE'
                            WHEN 64 THEN 'INSTEAD OF'
                            ELSE 'AFTER'
                        END AS timing,
                        pg_get_triggerdef(t.oid) AS definition
                    FROM pg_trigger t
                    JOIN pg_class c ON c.oid = t.tgrelid
                    JOIN pg_namespace n ON n.oid = c.relnamespace
                    LEFT JOIN LATERAL (
                        SELECT string_agg(
                            CASE
                                WHEN (t.tgtype & 4) != 0 AND x = 1 THEN 'INSERT'
                                WHEN (t.tgtype & 8) != 0 AND x = 2 THEN 'DELETE'
                                WHEN (t.tgtype & 16) != 0 AND x = 3 THEN 'UPDATE'
                                WHEN (t.tgtype & 32) != 0 AND x = 4 THEN 'TRUNCATE'
                            END, ' OR '
                        ) AS text FROM generate_series(1,4) x
                    ) em ON true
                    WHERE n.nspname = $1
                      AND NOT t.tgisinternal
                    ORDER BY c.relname, t.tgname
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| crate::types::TriggerInfo {
                    name: r.get(0),
                    table_name: r.get(1),
                    event: r.get::<_, Option<String>>(2).unwrap_or_default(),
                    timing: r.get(3),
                    definition: r.get(4),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_sequences(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<crate::types::SequenceInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(_) => Ok(vec![]),
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        s.sequencename AS name,
                        s.data_type::text,
                        s.start_value::text,
                        s.last_value::text,
                        s.increment_by::text,
                        s.min_value::text,
                        s.max_value::text
                    FROM pg_sequences s
                    WHERE s.schemaname = $1
                    ORDER BY s.sequencename
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| crate::types::SequenceInfo {
                    name: r.get(0),
                    data_type: r.get(1),
                    start_value: r.get(2),
                    current_value: r.get(3),
                    increment: r.get(4),
                    min_value: r.get(5),
                    max_value: r.get(6),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_enums(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<crate::types::EnumInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(_) => Ok(vec![]),
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        t.typname AS name,
                        array_agg(e.enumlabel ORDER BY e.enumsortorder) AS values
                    FROM pg_type t
                    JOIN pg_enum e ON e.enumtypid = t.oid
                    JOIN pg_namespace n ON n.oid = t.typnamespace
                    WHERE n.nspname = $1
                    GROUP BY t.typname
                    ORDER BY t.typname
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| crate::types::EnumInfo {
                    name: r.get(0),
                    values: r.get::<_, Vec<String>>(1),
                })
                .collect())
        }
    }
}

#[tauri::command]
pub async fn get_extensions(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<crate::types::ExtensionInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(_) => Ok(vec![]),
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        e.extname AS name,
                        e.extversion AS version,
                        COALESCE(c.description, '') AS description
                    FROM pg_extension e
                    LEFT JOIN pg_description c ON c.objoid = e.oid
                    ORDER BY e.extname
                    "#,
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| crate::types::ExtensionInfo {
                    name: r.get(0),
                    version: r.get(1),
                    description: r.get(2),
                })
                .collect())
        }
    }
}

// ── Backup / Restore (pg_dump / pg_restore) ──────────────────────────

#[tauri::command]
pub async fn pg_dump_backup(
    app: AppHandle,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: String,
    format: String,
    schema_only: bool,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let (ext, fmt_flag) = match format.as_str() {
        "custom" => ("dump", "custom"),
        "tar" => ("tar", "tar"),
        "plain" => ("sql", "plain"),
        _ => ("sql", "plain"),
    };

    let file_path = app
        .dialog()
        .file()
        .set_title("Save Backup")
        .add_filter("Backup", &[ext])
        .set_file_name(&format!("{}.{}", database, ext))
        .blocking_save_file();

    let path = match file_path {
        Some(p) => p.as_path().unwrap().to_path_buf(),
        None => return Ok("Backup cancelled".to_string()),
    };

    let mut cmd = tokio::process::Command::new("pg_dump");
    cmd.arg("--host").arg(&host)
        .arg("--port").arg(port.to_string())
        .arg("--username").arg(&user)
        .arg("--format").arg(fmt_flag)
        .arg("--file").arg(&path)
        .arg("--no-password");

    if schema_only {
        cmd.arg("--schema-only");
    }

    cmd.arg(&database);
    cmd.env("PGPASSWORD", &password);

    let output = cmd.output().await
        .map_err(|e| format!("Failed to run pg_dump: {}. Is pg_dump installed?", e))?;

    if output.status.success() {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Ok(format!("Backup saved ({} bytes)", size))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("pg_dump failed: {}", stderr.trim()))
    }
}

#[tauri::command]
pub async fn pg_restore_backup(
    app: AppHandle,
    host: String,
    port: u16,
    database: String,
    user: String,
    password: String,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let file_path = app
        .dialog()
        .file()
        .set_title("Select Backup File")
        .add_filter("Backup", &["dump", "tar", "sql", "backup"])
        .add_filter("All Files", &["*"])
        .blocking_pick_file();

    let path = match file_path {
        Some(p) => p.as_path().unwrap().to_path_buf(),
        None => return Ok("Restore cancelled".to_string()),
    };

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext == "sql" {
        let sql = std::fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read file: {}", e))?;
        let mut cmd = tokio::process::Command::new("psql");
        cmd.arg("--host").arg(&host)
            .arg("--port").arg(port.to_string())
            .arg("--username").arg(&user)
            .arg("--dbname").arg(&database)
            .arg("--no-password");
        cmd.env("PGPASSWORD", &password);
        cmd.stdin(std::process::Stdio::piped());

        let mut child = cmd.spawn()
            .map_err(|e| format!("Failed to run psql: {}. Is psql installed?", e))?;

        if let Some(mut stdin) = child.stdin.take() {
            use tokio::io::AsyncWriteExt;
            stdin.write_all(sql.as_bytes()).await
                .map_err(|e| format!("Failed to write to psql: {}", e))?;
        }

        let output = child.wait_with_output().await
            .map_err(|e| format!("psql error: {}", e))?;

        if output.status.success() {
            Ok("Restore completed successfully".to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("psql failed: {}", stderr.trim()))
        }
    } else {
        let mut cmd = tokio::process::Command::new("pg_restore");
        cmd.arg("--host").arg(&host)
            .arg("--port").arg(port.to_string())
            .arg("--username").arg(&user)
            .arg("--dbname").arg(&database)
            .arg("--no-password")
            .arg(&path);
        cmd.env("PGPASSWORD", &password);

        let output = cmd.output().await
            .map_err(|e| format!("Failed to run pg_restore: {}. Is pg_restore installed?", e))?;

        if output.status.success() {
            Ok("Restore completed successfully".to_string())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("pg_restore failed: {}", stderr.trim()))
        }
    }
}

// ── Roles & Permissions ───────────────────────────────────────────────

#[tauri::command]
pub async fn get_roles(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<Vec<crate::types::RoleInfo>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(_) => Ok(vec![]),
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        r.rolname AS name,
                        r.rolsuper AS is_superuser,
                        r.rolcanlogin AS can_login,
                        r.rolcreatedb AS can_create_db,
                        r.rolcreaterole AS can_create_role,
                        r.rolreplication AS is_replication,
                        r.rolconnlimit AS connection_limit,
                        CASE WHEN r.rolvaliduntil IS NOT NULL
                            THEN r.rolvaliduntil::text
                            ELSE NULL
                        END AS valid_until,
                        COALESCE(
                            (SELECT array_agg(g.rolname ORDER BY g.rolname)
                             FROM pg_auth_members m
                             JOIN pg_roles g ON g.oid = m.roleid
                             WHERE m.member = r.oid),
                            ARRAY[]::text[]
                        ) AS member_of,
                        CASE WHEN array_length(r.rolconfig, 1) > 0
                            THEN array_to_string(r.rolconfig, ', ')
                            ELSE NULL
                        END AS config
                    FROM pg_roles r
                    ORDER BY r.rolcanlogin DESC, r.rolname
                    "#,
                    &[],
                )
                .await
                .map_err(pg_err_str)?;
            Ok(rows
                .iter()
                .map(|r| crate::types::RoleInfo {
                    name: r.get(0),
                    is_superuser: r.get(1),
                    can_login: r.get(2),
                    can_create_db: r.get(3),
                    can_create_role: r.get(4),
                    is_replication: r.get(5),
                    connection_limit: r.get(6),
                    valid_until: r.get(7),
                    member_of: r.get::<_, Vec<String>>(8),
                    config: r.get(9),
                })
                .collect())
        }
    }
}

// ── EXPLAIN / Query Plan ──────────────────────────────────────────────

#[tauri::command]
pub async fn explain_query(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
    analyze: bool,
) -> Result<crate::types::ExplainResult, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            let sql_clone = sql.clone();
            tokio::task::spawn_blocking(move || {
                let db = c.lock().map_err(|e| e.to_string())?;
                let explain_sql = format!("EXPLAIN QUERY PLAN {}", sql_clone);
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
                Ok(crate::types::ExplainResult {
                    plan_json: plan_text,
                    execution_time_ms: 0.0,
                    planning_time_ms: 0.0,
                    total_cost: 0.0,
                    node_type: "SQLite Plan".to_string(),
                })
            })
            .await
            .map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let explain_sql = if analyze {
                format!("EXPLAIN (ANALYZE, COSTS, VERBOSE, BUFFERS, FORMAT JSON) {}", sql)
            } else {
                format!("EXPLAIN (COSTS, VERBOSE, FORMAT JSON) {}", sql)
            };
            let rows = client
                .query(&explain_sql as &str, &[])
                .await
                .map_err(pg_err_str)?;

            if rows.is_empty() {
                return Err("EXPLAIN returned no results".to_string());
            }

            let (plan_json, parsed) = if let Ok(v) = rows[0].try_get::<_, serde_json::Value>(0) {
                let s = serde_json::to_string(&v).unwrap_or_default();
                (s, v)
            } else {
                let text: String = rows[0].get(0);
                let v: serde_json::Value = serde_json::from_str(&text)
                    .map_err(|e| format!("Failed to parse plan: {}", e))?;
                (text, v)
            };

            let plan_obj = parsed.as_array()
                .and_then(|arr| arr.first())
                .ok_or("Empty plan array")?;

            let execution_time = plan_obj.get("Execution Time")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let planning_time = plan_obj.get("Planning Time")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let plan_node = plan_obj.get("Plan").unwrap_or(plan_obj);
            let total_cost = plan_node.get("Total Cost")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let node_type = plan_node.get("Node Type")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown")
                .to_string();

            Ok(crate::types::ExplainResult {
                plan_json,
                execution_time_ms: execution_time,
                planning_time_ms: planning_time,
                total_cost,
                node_type,
            })
        }
    }
}

// ── Data Import ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn import_data(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: crate::types::ImportRequest,
) -> Result<crate::types::ImportResult, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    let file_content = std::fs::read_to_string(&request.file_path)
        .map_err(|e| format!("Failed to read file: {}", e))?;

    let (columns, data_rows): (Vec<String>, Vec<Vec<String>>) = match request.format.as_str() {
        "json" => {
            let parsed: Vec<serde_json::Map<String, serde_json::Value>> =
                serde_json::from_str(&file_content)
                    .map_err(|e| format!("Invalid JSON: {}", e))?;
            if parsed.is_empty() {
                return Ok(crate::types::ImportResult {
                    rows_imported: 0,
                    rows_skipped: 0,
                    errors: vec!["JSON array is empty".to_string()],
                });
            }
            let cols: Vec<String> = parsed[0].keys().cloned().collect();
            let rows: Vec<Vec<String>> = parsed
                .iter()
                .map(|obj| {
                    cols.iter()
                        .map(|c| match obj.get(c) {
                            Some(serde_json::Value::Null) => "NULL".to_string(),
                            Some(serde_json::Value::String(s)) => s.clone(),
                            Some(v) => v.to_string(),
                            None => "NULL".to_string(),
                        })
                        .collect()
                })
                .collect();
            (cols, rows)
        }
        _ => {
            let delimiter = request.delimiter.as_deref().unwrap_or(",");
            let delim_byte = delimiter.as_bytes().first().copied().unwrap_or(b',');
            let mut rdr = csv::ReaderBuilder::new()
                .delimiter(delim_byte)
                .has_headers(request.has_header)
                .from_reader(file_content.as_bytes());

            let cols: Vec<String> = if request.has_header {
                rdr.headers()
                    .map_err(|e| format!("CSV header error: {}", e))?
                    .iter()
                    .map(|h| h.to_string())
                    .collect()
            } else {
                let first = rdr.records().next();
                match first {
                    Some(Ok(rec)) => (0..rec.len()).map(|i| format!("column_{}", i + 1)).collect(),
                    _ => return Err("CSV file is empty".to_string()),
                }
            };

            let rows: Vec<Vec<String>> = rdr
                .records()
                .filter_map(|r| r.ok())
                .map(|rec| rec.iter().map(|f| f.to_string()).collect())
                .collect();
            (cols, rows)
        }
    };

    if data_rows.is_empty() {
        return Ok(crate::types::ImportResult {
            rows_imported: 0,
            rows_skipped: 0,
            errors: vec!["No data rows found".to_string()],
        });
    }

    let mut imported: u64 = 0;
    let mut skipped: u64 = 0;
    let mut errors: Vec<String> = Vec::new();

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || {
                let db = c.lock().map_err(|e| e.to_string())?;
                let placeholders = columns.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
                let col_list = columns.iter().map(|c| format!("\"{}\"", c)).collect::<Vec<_>>().join(", ");
                let table_ref = format!("\"{}\"", request.table);
                let sql = format!("INSERT INTO {} ({}) VALUES ({})", table_ref, col_list, placeholders);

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
                Ok::<_, String>(crate::types::ImportResult { rows_imported: imported, rows_skipped: skipped, errors })
            })
            .await
            .map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let col_list = columns.iter().map(|c| format!("\"{}\"", c)).collect::<Vec<_>>().join(", ");
            let table_ref = if request.schema.is_empty() || request.schema == "public" {
                format!("\"{}\"", request.table)
            } else {
                format!("\"{}\".\"{}\"", request.schema, request.table)
            };

            let conflict_clause = match request.on_conflict.as_str() {
                "skip" => " ON CONFLICT DO NOTHING",
                _ => "",
            };

            for (i, row) in data_rows.iter().enumerate() {
                let values: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v == "NULL" || v.is_empty() {
                            "NULL".to_string()
                        } else {
                            format!("'{}'", v.replace('\'', "''"))
                        }
                    })
                    .collect();

                let insert_sql = format!(
                    "INSERT INTO {} ({}) VALUES ({}){}",
                    table_ref,
                    col_list,
                    values.join(", "),
                    conflict_clause
                );

                match client.execute(&insert_sql as &str, &[]).await {
                    Ok(_) => imported += 1,
                    Err(e) => {
                        skipped += 1;
                        if errors.len() < 10 {
                            errors.push(format!("Row {}: {}", i + 1, pg_err_str(e)));
                        }
                    }
                }
            }

            Ok(crate::types::ImportResult { rows_imported: imported, rows_skipped: skipped, errors })
        }
    }
}

// ── SSH Tunnel ────────────────────────────────────────────────────────

#[tauri::command]
pub async fn start_ssh_tunnel(
    ssh_config: crate::types::SshConfig,
    target_host: String,
    target_port: u16,
) -> Result<u16, String> {
    use std::net::TcpListener;
    use tokio::process::Command;

    let local_port = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to find free port: {}", e))?
        .local_addr()
        .map_err(|e| format!("Failed to get local address: {}", e))?
        .port();

    let ssh_port_str = ssh_config.port.to_string();
    let forward_spec = format!("{}:{}:{}", local_port, target_host, target_port);

    let mut args = vec![
        "-N".to_string(),
        "-L".to_string(),
        forward_spec,
        "-p".to_string(),
        ssh_port_str,
        "-o".to_string(), "StrictHostKeyChecking=no".to_string(),
        "-o".to_string(), "ExitOnForwardFailure=yes".to_string(),
        "-o".to_string(), "ConnectTimeout=10".to_string(),
    ];

    if let Some(ref key_path) = ssh_config.key_path {
        if !key_path.is_empty() {
            args.push("-i".to_string());
            args.push(key_path.clone());
        }
    }

    let destination = format!("{}@{}", ssh_config.user, ssh_config.host);
    args.push(destination);

    let child = Command::new("ssh")
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start SSH tunnel: {}", e))?;

    tokio::time::sleep(tokio::time::Duration::from_millis(1500)).await;

    match child.id() {
        Some(_pid) => {
            std::mem::forget(child);
            Ok(local_port)
        }
        None => Err("SSH tunnel process terminated prematurely".to_string()),
    }
}

// ── Query History ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn history_record(
    app_db: State<'_, AppDb>,
    connection_id: String,
    database: String,
    sql: String,
    execution_time_ms: i64,
    row_count: i64,
    is_error: bool,
    error_message: Option<String>,
) -> Result<(), String> {
    let id = uuid::Uuid::new_v4().to_string();
    app_db
        .record_history(
            &id,
            &connection_id,
            &database,
            &sql,
            execution_time_ms,
            row_count,
            is_error,
            error_message.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
    search: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<crate::app_db::QueryHistoryRow>, String> {
    app_db
        .list_history(
            &connection_id,
            search.as_deref(),
            limit.unwrap_or(200),
            offset.unwrap_or(0),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_clear(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<i64, String> {
    app_db.clear_history(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_delete(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_history_entry(&id).map_err(|e| e.to_string())
}

// ── Saved Queries ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn saved_query_create(
    app_db: State<'_, AppDb>,
    connection_id: String,
    name: String,
    sql: String,
    database: Option<String>,
) -> Result<crate::app_db::SavedQueryRow, String> {
    let id = uuid::Uuid::new_v4().to_string();
    app_db
        .save_query(&id, &connection_id, &name, &sql, database.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::SavedQueryRow>, String> {
    app_db.list_saved_queries(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_update(
    app_db: State<'_, AppDb>,
    id: String,
    name: String,
    sql: String,
) -> Result<(), String> {
    app_db.update_saved_query(&id, &name, &sql).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn saved_query_delete(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_saved_query(&id).map_err(|e| e.to_string())
}

// ─── Claude Code CLI Status ───

#[derive(Debug, serde::Serialize)]
pub struct ClaudeCliStatus {
    installed: bool,
    authenticated: bool,
    email: Option<String>,
    error: Option<String>,
}

#[tauri::command]
pub async fn check_claude_cli_status() -> Result<ClaudeCliStatus, String> {
    let claude_path = match find_claude_binary() {
        Ok(p) => p,
        Err(_) => {
            return Ok(ClaudeCliStatus {
                installed: false,
                authenticated: false,
                email: None,
                error: None,
            });
        }
    };

    let output = tokio::process::Command::new(&claude_path)
        .args(["auth", "status"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("Failed to run claude auth status: {}", e))?;

    if !output.status.success() {
        return Ok(ClaudeCliStatus {
            installed: true,
            authenticated: false,
            email: None,
            error: None,
        });
    }

    // claude auth status outputs JSON with account info
    let stdout = String::from_utf8_lossy(&output.stdout);
    let email = serde_json::from_str::<serde_json::Value>(&stdout)
        .ok()
        .and_then(|v| v["email"].as_str().map(|s| s.to_string()));

    Ok(ClaudeCliStatus {
        installed: true,
        authenticated: true,
        email,
        error: None,
    })
}

// ── Persistent Storage Commands ──────────────────────────────────────────

#[tauri::command]
pub async fn list_saved_connections(
    app_db: State<'_, AppDb>,
) -> Result<Vec<crate::app_db::StoredConnection>, String> {
    app_db.list_connections().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_stored_connection(
    app_db: State<'_, AppDb>,
    connection: crate::app_db::StoredConnection,
    password: Option<String>,
) -> Result<(), String> {
    app_db.save_connection(&connection, password.as_deref()).map_err(|e| e.to_string())?;

    if let Some(ref pw) = password {
        if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &format!("conn:{}", connection.id)) {
            let _ = entry.set_password(pw);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_stored_connection(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_connection(&id).map_err(|e| e.to_string())?;

    if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &format!("conn:{}", id)) {
        let _ = entry.delete_credential();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_connection_password(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<String, String> {
    if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &format!("conn:{}", id)) {
        if let Ok(pw) = entry.get_password() {
            return Ok(pw);
        }
    }

    match app_db.get_connection_password(&id) {
        Ok(Some(pw)) => Ok(pw),
        Ok(None) => Err("No password stored".to_string()),
        Err(e) => Err(format!("DB error: {}", e)),
    }
}

#[tauri::command]
pub async fn get_app_setting(
    app_db: State<'_, AppDb>,
    key: String,
) -> Result<Option<String>, String> {
    app_db.get_setting(&key).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_app_setting(
    app_db: State<'_, AppDb>,
    key: String,
    value: String,
) -> Result<(), String> {
    app_db.set_setting(&key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_workspace_state(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Option<String>, String> {
    app_db.get_workspace(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_workspace_state(
    app_db: State<'_, AppDb>,
    connection_id: String,
    state: String,
) -> Result<(), String> {
    app_db.save_workspace(&connection_id, &state).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_secret(
    key: String,
    value: String,
) -> Result<(), String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &key)
        .map_err(|e| format!("Keychain error: {}", e))?;
    entry.set_password(&value)
        .map_err(|e| format!("Keychain set error: {}", e))
}

#[tauri::command]
pub async fn get_secret(
    key: String,
) -> Result<Option<String>, String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &key)
        .map_err(|e| format!("Keychain error: {}", e))?;
    match entry.get_password() {
        Ok(pw) => Ok(Some(pw)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Keychain get error: {}", e)),
    }
}

#[tauri::command]
pub async fn delete_secret(
    key: String,
) -> Result<(), String> {
    if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &key) {
        let _ = entry.delete_credential();
    }
    Ok(())
}

// ── AI Attachments ────────────────────────────────────────────────────

#[derive(Debug, Clone, serde::Serialize)]
pub struct AttachmentFile {
    pub name: String,
    pub path: String,
    pub content: String,
    pub bytes: u64,
    pub truncated: bool,
}

/// Read a dropped/selected file as UTF-8 text so it can be attached to an AI
/// chat as context. Rejects directories, oversized files, and binary content.
#[tauri::command]
pub async fn read_attachment(path: String) -> Result<AttachmentFile, String> {
    const MAX_BYTES: u64 = 1024 * 1024; // 1 MB on disk
    const MAX_CHARS: usize = 200_000; // hard cap on characters sent to the model

    let p = std::path::Path::new(&path);
    let name = p
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();

    let meta = std::fs::metadata(p).map_err(|e| format!("Can't read file: {}", e))?;
    if !meta.is_file() {
        return Err("Not a file".to_string());
    }
    let bytes = meta.len();
    if bytes > MAX_BYTES {
        return Err(format!(
            "File too large ({:.1} MB). Max 1 MB.",
            bytes as f64 / 1_048_576.0
        ));
    }

    let raw = std::fs::read(p).map_err(|e| format!("Can't read file: {}", e))?;
    // A NUL byte is a strong signal the file is binary, not text.
    if raw.contains(&0) {
        return Err("Binary files aren't supported — attach text files (SQL, CSV, JSON, logs, code).".to_string());
    }
    let mut content =
        String::from_utf8(raw).map_err(|_| "File isn't valid UTF-8 text".to_string())?;

    let mut truncated = false;
    if content.chars().count() > MAX_CHARS {
        content = content.chars().take(MAX_CHARS).collect();
        truncated = true;
    }

    Ok(AttachmentFile {
        name,
        path,
        content,
        bytes,
        truncated,
    })
}

// ─── Schema-wide Foreign Keys (ER diagram) ───

/// All FK edges in a schema in one round trip, keyed by the referencing table.
#[tauri::command]
pub async fn get_schema_foreign_keys(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<std::collections::HashMap<String, Vec<ForeignKeyDetail>>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || {
                let mut map = std::collections::HashMap::new();
                for t in crate::sqlite::get_tables(&c, &schema)? {
                    if t.table_type != "BASE TABLE" {
                        continue;
                    }
                    let fks = crate::sqlite::get_foreign_keys(&c, &schema, &t.name)?;
                    if !fks.is_empty() {
                        map.insert(t.name, fks);
                    }
                }
                Ok(map)
            })
            .await
            .map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            let rows = client
                .query(
                    r#"
                    SELECT
                        t.relname    AS table_name,
                        att.attname  AS column_name,
                        fn.nspname   AS foreign_schema,
                        fc.relname   AS foreign_table,
                        fatt.attname AS foreign_column,
                        con.conname  AS constraint_name
                    FROM pg_constraint con
                    JOIN pg_class t      ON t.oid  = con.conrelid
                    JOIN pg_namespace n  ON n.oid  = t.relnamespace
                    JOIN pg_class fc     ON fc.oid = con.confrelid
                    JOIN pg_namespace fn ON fn.oid = fc.relnamespace,
                    LATERAL unnest(con.conkey)  WITH ORDINALITY AS ck(num, ord),
                    LATERAL unnest(con.confkey) WITH ORDINALITY AS fk(num, ord)
                    JOIN pg_attribute att  ON att.attrelid  = t.oid  AND att.attnum = ck.num
                    JOIN pg_attribute fatt ON fatt.attrelid = fc.oid AND fatt.attnum = fk.num
                    WHERE con.contype = 'f'
                      AND n.nspname  = $1
                      AND ck.ord     = fk.ord
                    ORDER BY t.relname, con.conname, ck.ord
                    "#,
                    &[&schema],
                )
                .await
                .map_err(pg_err_str)?;
            let mut map: std::collections::HashMap<String, Vec<ForeignKeyDetail>> =
                std::collections::HashMap::new();
            for r in &rows {
                map.entry(r.get(0)).or_default().push(ForeignKeyDetail {
                    column_name: r.get(1),
                    foreign_schema: r.get(2),
                    foreign_table: r.get(3),
                    foreign_column: r.get(4),
                    constraint_name: r.get(5),
                });
            }
            Ok(map)
        }
    }
}

// ── Multi-statement Execution ─────────────────────────────────────────

#[tauri::command]
pub async fn execute_multi(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
) -> Result<Vec<QueryResult>, String> {
    let manager = db.lock().await;
    let conn = manager.get_conn(&connection_id)?;
    drop(manager);

    match conn {
        DbConn::Sqlite(c) => {
            tokio::task::spawn_blocking(move || crate::sqlite::execute_multi(&c, &sql))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(client) => {
            use tokio_postgres::SimpleQueryMessage;
            let start = Instant::now();
            let messages = client.simple_query(&sql).await.map_err(pg_err_str)?;
            let elapsed = start.elapsed().as_millis();

            let mut results = Vec::new();
            let mut columns: Option<Vec<ColumnInfo>> = None;
            let mut rows: Vec<Vec<Option<String>>> = Vec::new();
            for msg in messages {
                match msg {
                    SimpleQueryMessage::RowDescription(cols) => {
                        columns = Some(cols.iter().map(|c| ColumnInfo {
                            name: c.name().to_string(),
                            type_name: "text".to_string(),
                        }).collect());
                    }
                    SimpleQueryMessage::Row(row) => {
                        rows.push((0..row.len()).map(|i| row.get(i).map(str::to_string)).collect());
                    }
                    SimpleQueryMessage::CommandComplete(n) => {
                        let is_mutation = columns.is_none();
                        results.push(QueryResult {
                            columns: columns.take().unwrap_or_default(),
                            row_count: rows.len(),
                            rows: std::mem::take(&mut rows),
                            execution_time_ms: elapsed,
                            is_mutation,
                            affected_rows: is_mutation.then_some(n),
                        });
                    }
                    _ => {}
                }
            }
            Ok(results)
        }
    }
}

// ── LISTEN / NOTIFY ───────────────────────────────────────────────────

#[derive(Clone, serde::Serialize)]
pub struct PgNotification {
    pub listen_id: String,
    pub channel: String,
    pub payload: String,
    pub pid: i32,
}

fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

async fn listener_client(
    db: &SharedDbManager,
    listen_id: &str,
) -> Result<std::sync::Arc<tokio_postgres::Client>, String> {
    db.lock().await
        .listeners
        .get(listen_id)
        .map(|(c, _)| c.clone())
        .ok_or_else(|| "Listener is not running".to_string())
}

#[tauri::command]
pub async fn notify_listen(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    connection_id: String,
    listen_id: String,
    channels: Vec<String>,
) -> Result<(), String> {
    use tauri::Emitter;
    let config = {
        let manager = db.lock().await;
        if manager.listeners.contains_key(&listen_id) { None } else { Some(manager.get_config(&connection_id)?) }
    };
    if let Some(config) = config {
        let id = listen_id.clone();
        let (client, handle) = crate::db::pg_connect(&config, move |msg| {
            if let tokio_postgres::AsyncMessage::Notification(n) = msg {
                let _ = app.emit("pg-notification", PgNotification {
                    listen_id: id.clone(),
                    channel: n.channel().to_string(),
                    payload: n.payload().to_string(),
                    pid: n.process_id(),
                });
            }
        }).await?;
        let mut manager = db.lock().await;
        if let Some((_, old)) = manager.listeners.insert(listen_id.clone(), (std::sync::Arc::new(client), handle)) {
            old.abort();
        }
    }

    let client = listener_client(&db, &listen_id).await?;
    for ch in channels {
        client.batch_execute(&format!("LISTEN {}", quote_ident(&ch))).await.map_err(pg_err_str)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn notify_unlisten(
    db: State<'_, SharedDbManager>,
    listen_id: String,
    channels: Vec<String>,
) -> Result<(), String> {
    let client = listener_client(&db, &listen_id).await?;
    for ch in channels {
        client.batch_execute(&format!("UNLISTEN {}", quote_ident(&ch))).await.map_err(pg_err_str)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn notify_stop(
    db: State<'_, SharedDbManager>,
    listen_id: String,
) -> Result<(), String> {
    if let Some((_, handle)) = db.lock().await.listeners.remove(&listen_id) {
        handle.abort();
    }
    Ok(())
}


// ─── AI Ghost-Text Completion ───

#[tauri::command]
pub async fn ai_complete_sql(request: AiCompleteSqlRequest) -> Result<String, String> {
    let http = reqwest::Client::new();

    let db_name = if request.db_type == "sqlite" { "SQLite" } else { "PostgreSQL" };
    let system_prompt = format!(
        "You are a {db_name} autocomplete engine. The user's cursor is at <CURSOR>. Return ONLY the \
         text to insert at the cursor to continue the SQL — no repetition of the existing text, no \
         explanations, no markdown fences. Keep it short (at most a few lines). Return an empty \
         response if nothing useful fits.\n\n\
         DATABASE SCHEMA:\n{}",
        request.schema_context
    );
    let user_message = format!("{}<CURSOR>{}", request.prefix, request.suffix);

    let result = call_ai_simple(
        &http,
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        &system_prompt,
        &user_message,
    )
    .await?;

    let mut text = result.as_str();
    if let Some(rest) = text.trim_start().strip_prefix("```") {
        text = rest.trim_start_matches("sql").trim_start_matches('\n');
    }
    Ok(text.trim_end().trim_end_matches("```").trim_end().to_string())
}


// ─── AI Connection Troubleshooter ───

#[tauri::command]
pub async fn ai_troubleshoot_connection(
    error: String,
    details: String,
    provider: String,
    api_key: String,
    model: Option<String>,
    base_url: Option<String>,
) -> Result<String, String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let system_prompt = "You are a database connection troubleshooter for a desktop SQL client. \
        Given a connection error and the (non-secret) connection parameters, explain the most likely \
        causes and concrete steps to fix them, most likely first. Be concise: a short markdown list, \
        no preamble. Never ask the user to share passwords or keys.";
    let user_message = format!("Connection error:\n{}\n\nConnection parameters:\n{}", error, details);
    call_ai_simple(
        &http,
        &provider,
        &api_key,
        model.as_deref(),
        base_url.as_deref(),
        system_prompt,
        &user_message,
    )
    .await
}

// ─── Save text (e.g. AI markdown) to a user-chosen file ───

#[tauri::command]
pub async fn save_text_file(
    app: AppHandle,
    content: String,
    default_name: String,
    extension: String,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let file_path = app
        .dialog()
        .file()
        .set_title("Save as")
        .add_filter(&extension.to_uppercase(), &[extension.as_str()])
        .set_file_name(&default_name)
        .blocking_save_file();
    match file_path {
        Some(path) => {
            let p = path.into_path().map_err(|e| e.to_string())?;
            std::fs::write(p, content).map_err(|e| e.to_string())?;
            Ok(true)
        }
        None => Ok(false),
    }
}
