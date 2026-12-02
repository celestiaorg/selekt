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
            msg.push_str(&format!("\nPosition: {}", format_error_position(pos)));
        }
        msg
    } else {
        e.to_string()
    }
}

fn format_error_position(pos: &tokio_postgres::error::ErrorPosition) -> String {
    use tokio_postgres::error::ErrorPosition;
    match pos {
        ErrorPosition::Original(p) => format!("character {}", p),
        ErrorPosition::Internal { position, query } => {
            format!("character {} of internal query: {}", position, query)
        }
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
    tunnels: State<'_, crate::SshTunnels>,
    connection_id: String,
) -> Result<bool, String> {
    let mut manager = db.lock().await;
    manager.disconnect(&connection_id);
    tunnels.0.lock().unwrap().remove(&connection_id);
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
                    JOIN pg_namespace fn ON fn.oid = fc.relnamespace
                    CROSS JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY AS k(num, fnum, ord)
                    JOIN pg_attribute att  ON att.attrelid  = t.oid  AND att.attnum = k.num
                    JOIN pg_attribute fatt ON fatt.attrelid = fc.oid AND fatt.attnum = k.fnum
                    WHERE con.contype = 'f'
                      AND n.nspname  = $1
                      AND t.relname  = $2
                    ORDER BY con.conname, k.ord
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

/// The system prompt stays the same while the user clicks around, so providers can
/// cache it (and resumed sessions keep their cached prefix). What changes per turn
/// (selected schema, open view/table, editor state) is returned as the turn's context,
/// sent after the prompt via [`with_context`].
fn build_ai_prompts(request: &AiRequest, active_table_detail: Option<&str>) -> (String, Option<String>) {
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

    system_parts.push_str(
        "\n\nEach user message may end with a <context> block describing the app right now: \
         the selected schema (the default schema for list_tables, open_table, describe_table, and \
         SQL queries unless the user says otherwise), what they are viewing, and their current \
         query, error, or results. It reflects the latest state and overrides earlier context.",
    );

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
           set_editor_sql, show_widget) — not pasted into your reply text.\n\n\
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
         - To show data visually inline in your reply, use show_widget: one query rendered as one \
           widget (chart, kpi, table, pivot, heatmap, or map). It runs the SQL server-side, so the \
           data never passes through you — efficient even for large result sets. Don't run the \
           query separately first. Use it for focused answers (\"what's our MRR?\" -> kpi, \
           \"signups by week\" -> line chart, \"top 10 customers\" -> table); several widgets in \
           one reply are fine.\n\
         - Pick the chart type: bar for comparing categories, horizontal_bar for long labels, line \
           for trends over time, area for volume, combo to mix bars and lines, pie for parts of a \
           whole (<8 slices), scatter for correlation, funnel for stage drop-off.\n\
         - When the user asks for a report or dashboard, or a broad analysis spanning several \
           questions, use create_report instead of a series of show_widget calls. Investigate \
           first with run_readonly_query, then build one report laid out like a BI dashboard: a \
           row of quarter-width KPI blocks (with compare_key for period-over-period change), a short \
           markdown summary of findings, half-width charts side by side, and full-width tables or \
           pivots for detail. Add a date-range filter (start_date/end_date) when the data is \
           time-based. Format money as currency and ratios as percent.\n\
         - To change an existing report (fix an erroring block, tweak a chart, add/remove/reorder \
           blocks, rename), use edit_report with targeted ops on block ids — never resend the whole \
           report. If you don't have the block ids from earlier in this chat, call get_report first \
           (without report_id it lists saved reports). Only use create_report for new reports.\n\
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

    fn set(v: &Option<String>) -> Option<&str> {
        v.as_deref().filter(|v| !v.is_empty())
    }
    let mut context = Vec::new();
    if let Some(schema) = set(&request.active_schema) {
        context.push(format!("Selected schema: {}", schema));
    }
    match (set(&request.active_view), set(&request.active_table)) {
        (Some(view), Some(table)) => context.push(format!("Viewing: {} (table: {})", view, table)),
        (Some(view), None) => context.push(format!("Viewing: {}", view)),
        (None, Some(table)) => context.push(format!("Viewing table: {}", table)),
        (None, None) => {}
    }
    if let Some(detail) = active_table_detail {
        context.push(format!("Active table detail (the table the user is viewing):\n{}", detail.trim()));
    }
    if let Some(query) = set(&request.current_query) {
        context.push(format!("Current query:\n```sql\n{}\n```", query));
    }
    if let Some(error) = set(&request.error_message) {
        context.push(format!("Error message:\n{}", error));
    }
    if let Some(preview) = set(&request.query_result_preview) {
        context.push(format!("Current query results (first rows):\n```\n{}\n```", preview));
    }
    (system_parts, Some(context.join("\n\n")).filter(|c| !c.is_empty()))
}

/// The user message as sent: the prompt, then its `<context>` block. Replays rebuild it
/// with this too, so the history matches what the provider saw byte for byte.
fn with_context(prompt: &str, context: Option<&str>) -> String {
    match context {
        Some(c) => format!("{}\n\n<context>\n{}\n</context>", prompt, c),
        None => prompt.to_string(),
    }
}

/// Convert loaded LLM thread messages into OpenAI-compatible message format, rebuilt
/// as they were sent (prompts with their `<context>`) so endpoint prefix caches hit.
/// Thinking stays out: chat-completions endpoints don't take it back.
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
                    let field = |kind: &str| msg.contents.iter()
                        .filter(|c| c.content_type == kind)
                        .filter_map(|c| serde_json::from_str::<serde_json::Value>(&c.content).ok()?["text"].as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let (text, context) = (field("text"), field("context"));
                    if !text.is_empty() {
                        let content = with_context(&text, Some(context.as_str()).filter(|c| !c.is_empty()));
                        result.push(serde_json::json!({"role": "user", "content": content}));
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
                if text_parts.is_empty() && tool_calls.is_empty() {
                    continue;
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

/// Convert loaded LLM thread messages into XML format for Claude CLI.
fn history_to_claude_cli_xml(messages: &[LlmMessageWithContents]) -> String {
    if messages.is_empty() { return String::new(); }
    let mut parts = vec![
        "This conversation started earlier; continue from the history below. Do not re-greet.".to_string(),
        "<conversation_history>".to_string(),
    ];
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

/// The new message for a fresh provider session: the chat so far, then the message.
/// A provider switch, a fork, or a lost provider session all land here.
fn with_transcript(messages: &[LlmMessageWithContents], user_message: &str) -> String {
    let history = history_to_claude_cli_xml(messages);
    if history.is_empty() {
        user_message.to_string()
    } else {
        format!("{}\n\n{}", history, user_message)
    }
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
    let uid = uuid::Uuid::now_v7().to_string();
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
            uid: uuid::Uuid::now_v7().to_string(),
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

/// Reasoning text in a chat-completions delta: `reasoning_content` (DeepSeek, Qwen,
/// vLLM) or `reasoning` (OpenRouter, Ollama).
fn reasoning_delta(delta: &serde_json::Value) -> Option<&str> {
    delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str()).filter(|t| !t.is_empty())
}

/// Parse SSE-formatted byte stream, extracting text deltas and sending them via channel.
async fn stream_sse(
    resp: &mut reqwest::Response,
    on_event: &Channel<AiStreamEvent>,
    full_content: &mut String,
    usage: &mut crate::types::TokenUsage,
    recorder: &crate::recorder::SharedRecorder,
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
                        if json["usage"].is_object() {
                            *usage += crate::types::TokenUsage::openai(&json["usage"]);
                        }
                        if let Some(t) = reasoning_delta(&json["choices"][0]["delta"]) {
                            recorder.lock().unwrap().thinking(t);
                        }
                        if let Some(text) = extract_field(&json) {
                            if !text.is_empty() {
                                full_content.push_str(text);
                                recorder.lock().unwrap().text(text);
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
  {"type":"function","function":{"name":"show_widget","description":"Run a SQL query and render the result inline in the chat as a single widget — any widget a report can hold (kpi, chart, table, pivot, heatmap, map). The query runs server-side and the rows never pass through you, so this is efficient even for large results. Use it for one-off answers; use create_report when the user wants a saved, multi-widget report or dashboard. The result lists the row count and columns, or the query error.","parameters":{"type":"object","properties":{"type":{"type":"string","enum":["kpi","chart","table","pivot","heatmap","map"],"description":"kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"title":{"type":"string"},"sql":{"type":"string","description":"Query whose rows feed the widget"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type","sql"]}}},
  {"type":"function","function":{"name":"create_report","description":"Build or revise a saved report (dashboard) and open it in its own tab. Use for reports, dashboards, summaries, or analyses that combine narrative with KPIs, charts, and tables. Queries run server-side; results never pass through you. The tool result lists each block's row count and columns or its error, so you can fix problems with edit_report. Layout: blocks flow left-to-right in a 12-column grid; set width to place them side by side (e.g. four quarter-width KPIs, then two half-width charts, then a full-width table). Filters: declare filters and reference them in any block SQL as {{name}} (unquoted; it becomes a properly quoted literal, or NULL when empty), e.g. WHERE created_at >= {{start_date}} AND ({{region}} IS NULL OR region = {{region}}). Formats for numbers: number, integer, compact, percent (0.12 -> 12%), currency (USD) or currency:EUR, etc.","parameters":{"type":"object","properties":{"report_id":{"type":"string","description":"Rewrite this existing report from scratch. Prefer edit_report for changes; omit to create a new report."},"title":{"type":"string","description":"Report title"},"filters":{"type":"array","description":"Optional user-adjustable inputs shown above the report","items":{"type":"object","properties":{"name":{"type":"string","description":"Placeholder name used as {{name}} in SQL"},"label":{"type":"string"},"type":{"type":"string","enum":["date","text","number","select"]},"default":{"type":"string","description":"Initial value (YYYY-MM-DD for dates). Omit for no filter (NULL)."},"options":{"type":"array","items":{"type":"string"},"description":"select: fixed options"},"options_sql":{"type":"string","description":"select: query whose first column supplies the options"}},"required":["name","type"]}},"blocks":{"type":"array","description":"Ordered report blocks","items":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type"]}}},"required":["title","blocks"]}}},
  {"type":"function","function":{"name":"get_report","description":"Read a saved report's definition (title, filters, and every block with its id, type, and SQL) so you can edit it. Call without report_id to list saved reports for this connection. Only needed when the block ids aren't already in this conversation.","parameters":{"type":"object","properties":{"report_id":{"type":"string","description":"Report to read; omit to list saved reports"}},"required":[]}}},
  {"type":"function","function":{"name":"edit_report","description":"Make targeted changes to a saved report instead of resending it with create_report. Ops apply in order and are all-or-nothing; target blocks by their exact 6-character id (e.g. k7q2xf) as returned by create_report/get_report; copy ids verbatim, never guess them. update: shallow-merge fields into a block (set a field to null to remove it). replace: swap a block's whole definition, keeping its id. add: insert a new block after/before a block id (default: end). remove: delete a block. move: reposition a block after/before another id. set_title / set_filters: change report title or replace the whole filters list. The report re-runs and reopens in the app; the result lists every block's id with its row count or error.","parameters":{"type":"object","properties":{"report_id":{"type":"string"},"ops":{"type":"array","items":{"type":"object","properties":{"op":{"type":"string","enum":["update","replace","add","remove","move","set_title","set_filters"]},"id":{"type":"string","description":"Target block id (update, replace, remove, move)"},"after":{"type":"string","description":"add/move: place after this block id"},"before":{"type":"string","description":"add/move: place before this block id"},"block":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"description":"update: only the fields to change. replace/add: a full block definition (same shape as create_report blocks)."},"title":{"type":"string","description":"set_title"},"filters":{"type":"array","items":{"type":"object"},"description":"set_filters: the complete new filters list (same shape as create_report filters)"}},"required":["op"]}}},"required":["report_id","ops"]}}}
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
  {"name":"show_widget","description":"Run a SQL query and render the result inline in the chat as a single widget — any widget a report can hold (kpi, chart, table, pivot, heatmap, map). The query runs server-side and the rows never pass through you, so this is efficient even for large results. Use it for one-off answers; use create_report when the user wants a saved, multi-widget report or dashboard. The result lists the row count and columns, or the query error.","input_schema":{"type":"object","properties":{"type":{"type":"string","enum":["kpi","chart","table","pivot","heatmap","map"],"description":"kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"title":{"type":"string"},"sql":{"type":"string","description":"Query whose rows feed the widget"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type","sql"]}},
  {"name":"create_report","description":"Build or revise a saved report (dashboard) and open it in its own tab. Use for reports, dashboards, summaries, or analyses that combine narrative with KPIs, charts, and tables. Queries run server-side; results never pass through you. The tool result lists each block's row count and columns or its error, so you can fix problems with edit_report. Layout: blocks flow left-to-right in a 12-column grid; set width to place them side by side (e.g. four quarter-width KPIs, then two half-width charts, then a full-width table). Filters: declare filters and reference them in any block SQL as {{name}} (unquoted; it becomes a properly quoted literal, or NULL when empty), e.g. WHERE created_at >= {{start_date}} AND ({{region}} IS NULL OR region = {{region}}). Formats for numbers: number, integer, compact, percent (0.12 -> 12%), currency (USD) or currency:EUR, etc.","input_schema":{"type":"object","properties":{"report_id":{"type":"string","description":"Rewrite this existing report from scratch. Prefer edit_report for changes; omit to create a new report."},"title":{"type":"string","description":"Report title"},"filters":{"type":"array","description":"Optional user-adjustable inputs shown above the report","items":{"type":"object","properties":{"name":{"type":"string","description":"Placeholder name used as {{name}} in SQL"},"label":{"type":"string"},"type":{"type":"string","enum":["date","text","number","select"]},"default":{"type":"string","description":"Initial value (YYYY-MM-DD for dates). Omit for no filter (NULL)."},"options":{"type":"array","items":{"type":"string"},"description":"select: fixed options"},"options_sql":{"type":"string","description":"select: query whose first column supplies the options"}},"required":["name","type"]}},"blocks":{"type":"array","description":"Ordered report blocks","items":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"required":["type"]}}},"required":["title","blocks"]}},
  {"name":"get_report","description":"Read a saved report's definition (title, filters, and every block with its id, type, and SQL) so you can edit it. Call without report_id to list saved reports for this connection. Only needed when the block ids aren't already in this conversation.","input_schema":{"type":"object","properties":{"report_id":{"type":"string","description":"Report to read; omit to list saved reports"}},"required":[]}},
  {"name":"edit_report","description":"Make targeted changes to a saved report instead of resending it with create_report. Ops apply in order and are all-or-nothing; target blocks by their exact 6-character id (e.g. k7q2xf) as returned by create_report/get_report; copy ids verbatim, never guess them. update: shallow-merge fields into a block (set a field to null to remove it). replace: swap a block's whole definition, keeping its id. add: insert a new block after/before a block id (default: end). remove: delete a block. move: reposition a block after/before another id. set_title / set_filters: change report title or replace the whole filters list. The report re-runs and reopens in the app; the result lists every block's id with its row count or error.","input_schema":{"type":"object","properties":{"report_id":{"type":"string"},"ops":{"type":"array","items":{"type":"object","properties":{"op":{"type":"string","enum":["update","replace","add","remove","move","set_title","set_filters"]},"id":{"type":"string","description":"Target block id (update, replace, remove, move)"},"after":{"type":"string","description":"add/move: place after this block id"},"before":{"type":"string","description":"add/move: place before this block id"},"block":{"type":"object","properties":{"type":{"type":"string","enum":["markdown","kpi","chart","table","pivot","heatmap","map"],"description":"markdown: narrative text. kpi: single headline number (one row; or several ordered rows with x_key for a trend sparkline, where the last row is current and the one before is the comparison). chart: bar/line/etc. table: rows (column_formats per column). pivot: cross-tab of row_key x column_key summing value_key. heatmap: pivot shaded by value. map: countries (region_key = country name or ISO alpha-2/numeric code, value_key) or points (lat_key, lng_key, optional value_key/label_key)."},"width":{"type":"string","enum":["full","two_thirds","half","third","quarter"],"description":"Grid width (default full; kpi defaults to quarter)"},"title":{"type":"string"},"text":{"type":"string","description":"markdown: content"},"sql":{"type":"string","description":"Query for every non-markdown block; may use {{filter}} placeholders"},"format":{"type":"string","description":"Number format: number | integer | compact | percent | currency | currency:<ISO code>"},"value_key":{"type":"string","description":"kpi/pivot/heatmap/map: value column (kpi defaults to first numeric column)"},"compare_key":{"type":"string","description":"kpi: column holding the previous-period value for a % change"},"compare_label":{"type":"string","description":"kpi: e.g. 'vs last month'"},"target_key":{"type":"string","description":"kpi: column holding a goal; shows a progress bar"},"lower_is_better":{"type":"boolean","description":"kpi: color decreases green (e.g. churn, latency)"},"chart_type":{"type":"string","enum":["bar","horizontal_bar","line","area","pie","scatter","combo","funnel"],"description":"chart: type. combo mixes bars and lines via series[].type"},"x_key":{"type":"string","description":"chart: label/X column. kpi: ordering column for trend mode"},"y_key":{"type":"string","description":"chart: primary value column"},"series":{"type":"array","items":{"type":"object","properties":{"key":{"type":"string"},"label":{"type":"string"},"type":{"type":"string","enum":["bar","line","area"]}}},"description":"chart: multiple value columns (type used by combo)"},"stacked":{"type":"boolean","description":"chart: stack series (bar/horizontal_bar/area)"},"column_formats":{"type":"object","additionalProperties":{"type":"string"},"description":"table: column name -> number format"},"row_key":{"type":"string","description":"pivot/heatmap: row label column"},"column_key":{"type":"string","description":"pivot/heatmap: column label column"},"mode":{"type":"string","enum":["countries","points"],"description":"map: mode"},"region_key":{"type":"string","description":"map countries: country column"},"lat_key":{"type":"string"},"lng_key":{"type":"string"},"label_key":{"type":"string"}},"description":"update: only the fields to change. replace/add: a full block definition (same shape as create_report blocks)."},"title":{"type":"string","description":"set_title"},"filters":{"type":"array","items":{"type":"object"},"description":"set_filters: the complete new filters list (same shape as create_report filters)"}},"required":["op"]}}},"required":["report_id","ops"]}}
]"#;

/// The connection's report session, opened on first use and reopened if it has dropped.
async fn report_client(
    db: &SharedDbManager,
    connection_id: &str,
) -> Result<std::sync::Arc<tokio::sync::Mutex<tokio_postgres::Client>>, String> {
    // A locked client is mid-query, so it is alive.
    let alive = |c: &tokio::sync::Mutex<tokio_postgres::Client>| c.try_lock().map_or(true, |c| !c.is_closed());
    let config = {
        let manager = db.lock().await;
        match manager.report_clients.get(connection_id) {
            Some((c, _)) if alive(c) => return Ok(c.clone()),
            _ => manager.get_config(connection_id)?,
        }
    };
    let (client, handle) = crate::db::pg_connect(&config, |_| {}).await?;
    let mut manager = db.lock().await;
    if let Some((c, _)) = manager.report_clients.get(connection_id).filter(|(c, _)| alive(c)) {
        handle.abort();
        return Ok(c.clone());
    }
    let client = std::sync::Arc::new(tokio::sync::Mutex::new(client));
    if let Some((_, old)) = manager.report_clients.insert(connection_id.to_string(), (client.clone(), handle)) {
        old.abort();
    }
    Ok(client)
}

/// Run a read-only query and fetch at most `max_rows` rows. Postgres uses a cursor inside a
/// READ ONLY transaction with a statement timeout on a dedicated session, so writes are rejected,
/// editor statements are unaffected, and the server stops after `max_rows`; SQLite rejects
/// statements that are not read-only queries.
async fn query_string_rows(
    db: &SharedDbManager,
    connection_id: &str,
    sql: &str,
    max_rows: usize,
) -> Result<(Vec<String>, Vec<Vec<Option<String>>>), String> {
    let conn = db.lock().await.get_conn(connection_id)?;
    match conn {
        DbConn::Sqlite(c) => {
            let sql_owned = sql.to_string();
            tokio::task::spawn_blocking(move || crate::sqlite::query_readonly(&c, &sql_owned, max_rows))
                .await.map_err(|e| e.to_string())?
        }
        DbConn::Postgres(_) => {
            let client = report_client(db, connection_id).await?;
            let sql = sql.to_string();
            // Spawned so the ROLLBACK still runs if the caller is dropped mid-query.
            let result = tokio::spawn(async move {
                let client = client.lock().await;
                let result = async {
                    client.batch_execute("BEGIN READ ONLY; SET LOCAL statement_timeout = '30s'").await?;
                    // Extended protocol: Postgres rejects multiple statements here, so the SQL
                    // cannot COMMIT its way out of the read-only transaction.
                    client.execute(&format!("DECLARE selekt_report NO SCROLL CURSOR FOR {}", sql), &[]).await?;
                    let stmt = client.prepare(&format!("FETCH {} FROM selekt_report", max_rows)).await?;
                    let rows = client.query(&stmt, &[]).await?;
                    Ok::<_, tokio_postgres::Error>((stmt, rows))
                }.await;
                client.batch_execute("ROLLBACK").await.ok();
                result
            }).await.map_err(|e| e.to_string())?;
            let (stmt, rows) = result.map_err(pg_err_str)?;
            let columns = stmt.columns().iter().map(|c| c.name().to_string()).collect();
            let rows = rows.iter().map(|row| {
                row.columns().iter().enumerate().map(|(i, col)| extract_cell(row, i, col)).collect()
            }).collect();
            Ok((columns, rows))
        }
    }
}

// simplify: every data block keeps at most this many rows; raise it or add paging if reports need full exports.
const REPORT_ROW_LIMIT: usize = 2000;

/// Report writes are compare-and-swap; on a concurrent change the run is redone on the fresh report.
const REPORT_SAVE_ATTEMPTS: usize = 3;
const REPORT_BUSY: &str = "The report changed while it was running; try again";

/// Render a filter value as a SQL literal: numbers are validated, everything else is quoted, empty is NULL.
fn filter_literal(filter_type: &str, value: &serde_json::Value) -> String {
    let s = match value {
        serde_json::Value::Null => return "NULL".into(),
        serde_json::Value::String(s) => s.trim().to_string(),
        other => other.to_string(),
    };
    if s.is_empty() {
        return "NULL".into();
    }
    if filter_type == "number" {
        return s.parse::<f64>().map(|n| n.to_string()).unwrap_or_else(|_| "NULL".into());
    }
    format!("'{}'", s.replace('\'', "''"))
}

/// Replace `{{name}}` placeholders with literals; unknown names are left untouched.
fn apply_filters(sql: &str, literals: &std::collections::HashMap<String, String>) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start + 2..].find("}}") else { break };
        let end = start + 4 + len;
        out.push_str(&rest[..start]);
        match literals.get(rest[start + 2..start + 2 + len].trim()) {
            Some(lit) => out.push_str(lit),
            None => out.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

// No 0/o/1/l/i, so ids survive being read back and retyped by a model.
const BLOCK_ID_ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";
const BLOCK_ID_LEN: usize = 6;

fn is_block_id(id: &str) -> bool {
    id.len() == BLOCK_ID_LEN && id.bytes().all(|c| BLOCK_ID_ALPHABET.contains(&c))
}

fn new_block_id() -> String {
    uuid::Uuid::new_v4().as_bytes()[..BLOCK_ID_LEN]
        .iter()
        .map(|b| BLOCK_ID_ALPHABET[*b as usize % BLOCK_ID_ALPHABET.len()] as char)
        .collect()
}

/// Give every block a unique random id. Random rather than sequential so a mistyped id
/// fails loudly instead of hitting a neighbouring block. Ids not in the server format
/// (model-invented or legacy) are replaced. Returns true if anything changed.
fn ensure_block_ids(spec: &mut serde_json::Value) -> bool {
    let Some(blocks) = spec["blocks"].as_array_mut() else { return false };
    let mut used = std::collections::HashSet::new();
    let mut missing = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        match b["id"].as_str().filter(|id| is_block_id(id)) {
            Some(id) if used.insert(id.to_string()) => {}
            _ => missing.push(i),
        }
    }
    for &i in &missing {
        let id = std::iter::repeat_with(new_block_id).find(|id| !used.contains(id)).unwrap();
        used.insert(id.clone());
        blocks[i]["id"] = id.into();
    }
    !missing.is_empty()
}

fn find_block(blocks: &[serde_json::Value], id: &serde_json::Value) -> Result<usize, String> {
    let id = id.as_str().ok_or("missing block id")?;
    blocks.iter().position(|b| b["id"] == id).ok_or_else(|| format!("no block with id {}", id))
}

/// Insertion point for add/move: after/before a block id, else the end.
fn block_slot(blocks: &[serde_json::Value], op: &serde_json::Value) -> Result<usize, String> {
    if !op["after"].is_null() {
        Ok(find_block(blocks, &op["after"])? + 1)
    } else if !op["before"].is_null() {
        find_block(blocks, &op["before"])
    } else {
        Ok(blocks.len())
    }
}

/// Apply edit_report ops in order. All-or-nothing: any failing op leaves the spec untouched.
fn apply_report_ops(spec: &serde_json::Value, ops: &[serde_json::Value]) -> Result<serde_json::Value, String> {
    let mut spec = spec.clone();
    ensure_block_ids(&mut spec);
    for (i, op) in ops.iter().enumerate() {
        let name = op["op"].as_str().unwrap_or("");
        let fail = |e: String| format!("op {} ({}): {}", i, name, e);
        match name {
            "set_title" => {
                spec["title"] = op["title"].as_str().ok_or_else(|| fail("missing title".into()))?.into();
            }
            "set_filters" => {
                if !op["filters"].is_array() {
                    return Err(fail("filters must be an array".into()));
                }
                spec["filters"] = op["filters"].clone();
            }
            _ => {
                if !spec["blocks"].is_array() {
                    spec["blocks"] = serde_json::json!([]);
                }
                let blocks = spec["blocks"].as_array_mut().unwrap();
                match name {
                    "update" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        let changes = op["block"].as_object().ok_or_else(|| fail("block must be an object".into()))?;
                        let target = blocks[idx].as_object_mut().unwrap();
                        for (k, v) in changes {
                            if k == "id" {
                                continue;
                            }
                            if v.is_null() {
                                target.remove(k);
                            } else {
                                target.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    "replace" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        if !op["block"].is_object() {
                            return Err(fail("block must be an object".into()));
                        }
                        let id = blocks[idx]["id"].clone();
                        blocks[idx] = op["block"].clone();
                        blocks[idx]["id"] = id;
                    }
                    "add" => {
                        if !op["block"].is_object() {
                            return Err(fail("block must be an object".into()));
                        }
                        let at = block_slot(blocks, op).map_err(fail)?;
                        blocks.insert(at, op["block"].clone());
                    }
                    "remove" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        blocks.remove(idx);
                    }
                    "move" => {
                        let idx = find_block(blocks, &op["id"]).map_err(fail)?;
                        let b = blocks.remove(idx);
                        match block_slot(blocks, op) {
                            Ok(at) => blocks.insert(at, b),
                            Err(e) => return Err(fail(e)),
                        }
                    }
                    _ => return Err(fail("unknown op; use update, replace, add, remove, move, set_title, set_filters".into())),
                }
            }
        }
        ensure_block_ids(&mut spec);
    }
    Ok(spec)
}

/// Run every query in a report spec. Returns the stored result plus one note per block for the agent.
pub async fn run_report(
    db: &SharedDbManager,
    connection_id: &str,
    spec: &serde_json::Value,
    filter_values: &serde_json::Value,
) -> (serde_json::Value, Vec<String>) {
    let mut notes = Vec::new();
    let mut literals = std::collections::HashMap::new();
    let mut filters = Vec::new();
    for f in spec["filters"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or_default();
        let value = filter_values.get(name).unwrap_or(&f["default"]);
        literals.insert(name.to_string(), filter_literal(f["type"].as_str().unwrap_or("text"), value));
        let mut resolved = f.clone();
        if let Some(sql) = f["options_sql"].as_str() {
            match query_string_rows(db, connection_id, sql, REPORT_ROW_LIMIT).await {
                Ok((_, rows)) => {
                    resolved["options"] = rows.into_iter().filter_map(|r| r.into_iter().next().flatten()).collect();
                }
                Err(e) => notes.push(format!("filter {}: options_sql error: {}", name, e)),
            }
        }
        filters.push(resolved);
    }

    let mut blocks = Vec::new();
    for b in spec["blocks"].as_array().into_iter().flatten() {
        let mut out = b.clone();
        let kind = b["type"].as_str().unwrap_or("markdown");
        let label = match b["title"].as_str().filter(|t| !t.is_empty()) {
            Some(t) => format!("{} {} \"{}\"", b["id"].as_str().unwrap_or("?"), kind, t),
            None => format!("{} {}", b["id"].as_str().unwrap_or("?"), kind),
        };
        if kind == "markdown" {
            let text = b["text"].as_str().unwrap_or("");
            notes.push(format!("{}: {}", label, truncate_utf8_public(&text.replace('\n', " "), 60)));
        }
        if let Some(sql) = b["sql"].as_str().filter(|_| kind != "markdown") {
            match query_string_rows(db, connection_id, &apply_filters(sql, &literals), REPORT_ROW_LIMIT + 1).await {
                Ok((columns, mut rows)) => {
                    let count = if rows.len() > REPORT_ROW_LIMIT { format!("{}+", REPORT_ROW_LIMIT) } else { rows.len().to_string() };
                    notes.push(format!("{}: {} rows, columns: {}", label, count, columns.join(", ")));
                    out["total_rows"] = rows.len().into();
                    rows.truncate(REPORT_ROW_LIMIT);
                    out["columns"] = columns.into();
                    out["rows"] = serde_json::to_value(rows).unwrap_or_default();
                }
                Err(e) => {
                    notes.push(format!("{}: ERROR {}", label, e));
                    out["error"] = e.into();
                }
            }
        }
        blocks.push(out);
    }

    let result = serde_json::json!({
        "blocks": blocks,
        "filters": filters,
        "refreshed_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    });
    (result, notes)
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

        "show_widget" => {
            if tool_input["sql"].as_str().is_none() {
                return Err("Missing sql parameter".into());
            }
            if tool_input["type"].as_str().map_or(true, |t| t == "markdown") {
                return Err("type must be one of kpi, chart, table, pivot, heatmap, map".into());
            }
            let spec = serde_json::json!({"blocks": [tool_input]});
            let (mut result, _) = run_report(db, connection_id, &spec, &serde_json::json!({})).await;
            let block = result["blocks"][0].take();
            if let Some(e) = block["error"].as_str() {
                return Err(format!("Query error: {}", e));
            }
            let total = block["total_rows"].as_u64().unwrap_or(0) as usize;
            let columns = block["columns"].as_array().into_iter().flatten()
                .filter_map(|c| c.as_str()).collect::<Vec<_>>().join(", ");
            let _ = on_event.send(AiStreamEvent::UiAction {
                action: "show_widget".to_string(),
                params: block.to_string(),
            });
            if total > REPORT_ROW_LIMIT {
                Ok(format!(
                    "Widget rendered with only the first {} rows; the query returned more, so it is partial. Aggregate in SQL to show the full result. Columns: {}",
                    REPORT_ROW_LIMIT, columns
                ))
            } else {
                Ok(format!("Widget rendered from {} rows. Columns: {}", total, columns))
            }
        }

        "create_report" => {
            let title = tool_input["title"].as_str().unwrap_or("Report");
            if !tool_input["blocks"].as_array().is_some_and(|b| b.iter().all(|b| b.is_object())) {
                return Err("blocks must be an array of block objects".into());
            }
            let app_db = app.state::<AppDb>();
            let existing = tool_input["report_id"].as_str()
                .and_then(|id| app_db.get_report(id).ok().flatten())
                .filter(|r| r.connection_id == connection_id);
            let id = existing.as_ref().map_or_else(|| uuid::Uuid::new_v4().to_string(), |r| r.id.clone());
            let mut spec = tool_input.clone();
            if let Some(o) = spec.as_object_mut() {
                o.remove("report_id");
            }
            ensure_block_ids(&mut spec);
            let filter_values = serde_json::json!({});
            let (result, notes) = run_report(db, connection_id, &spec, &filter_values).await;
            app_db.save_report(&id, connection_id, title, &spec, &filter_values, &result)
                .map_err(|e| e.to_string())?;
            let _ = on_event.send(AiStreamEvent::UiAction {
                action: "show_report".to_string(),
                params: serde_json::json!({"id": id, "title": title}).to_string(),
            });
            Ok(format!(
                "Report \"{}\" {} (report_id: {}). Use edit_report with these block ids for follow-up changes.\n{}",
                title,
                if existing.is_some() { "rewritten" } else { "saved and opened in a new tab" },
                id,
                notes.join("\n")
            ))
        }

        "get_report" => {
            let app_db = app.state::<AppDb>();
            let Some(id) = tool_input["report_id"].as_str().filter(|s| !s.is_empty()) else {
                let list = app_db.list_reports(connection_id).map_err(|e| e.to_string())?;
                if list.is_empty() {
                    return Ok("No saved reports for this connection.".into());
                }
                let lines: Vec<String> = list.iter()
                    .map(|r| format!("{}  \"{}\"  (updated {})", r.id, r.title, r.updated_at))
                    .collect();
                return Ok(format!("Saved reports:\n{}", lines.join("\n")));
            };
            let report = app_db.get_report(id).map_err(|e| e.to_string())?
                .filter(|r| r.connection_id == connection_id)
                .ok_or_else(|| format!("No report {} on this connection", id))?;
            let mut spec = report.spec.clone();
            if ensure_block_ids(&mut spec) {
                app_db.update_report_if_unchanged(&report, &report.title, &spec, &report.filter_values, &report.result)
                    .map_err(|e| e.to_string())?;
            }
            Ok(format!(
                "Report definition (block ids are what edit_report targets):\n{}\nCurrent filter values: {}",
                serde_json::to_string_pretty(&spec).unwrap_or_default(),
                report.filter_values
            ))
        }

        "edit_report" => {
            let id = tool_input["report_id"].as_str().ok_or("Missing report_id")?;
            let ops = tool_input["ops"].as_array().filter(|o| !o.is_empty()).ok_or("Missing ops")?;
            let app_db = app.state::<AppDb>();
            for _ in 0..REPORT_SAVE_ATTEMPTS {
                let report = app_db.get_report(id).map_err(|e| e.to_string())?
                    .filter(|r| r.connection_id == connection_id)
                    .ok_or_else(|| format!("No report {} on this connection", id))?;
                let spec = apply_report_ops(&report.spec, ops)?;
                let title = spec["title"].as_str().unwrap_or(&report.title).to_string();
                let (result, notes) = run_report(db, connection_id, &spec, &report.filter_values).await;
                if !app_db.update_report_if_unchanged(&report, &title, &spec, &report.filter_values, &result)
                    .map_err(|e| e.to_string())?
                {
                    continue;
                }
                let _ = on_event.send(AiStreamEvent::UiAction {
                    action: "show_report".to_string(),
                    params: serde_json::json!({"id": id, "title": title}).to_string(),
                });
                return Ok(format!("Applied {} edit(s) to \"{}\". Blocks now:\n{}", ops.len(), title, notes.join("\n")));
            }
            Err(REPORT_BUSY.into())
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
    let started = std::time::Instant::now();
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    // Build a lightweight schema context: just table names for orientation.
    // The AI uses list_tables / describe_table tools to discover column details.
    // If the user is viewing a specific table, include focused detail for that table + FK neighbors.
    let mut request = request;
    let mut active_table_detail: Option<String> = None;
    if let Some(ref conn_id) = request.connection_id.clone() {
        let active_schema = request.active_schema.clone().unwrap_or_else(|| "public".to_string());
        let active_table = request.active_table.clone();
        if let Ok((ctx, focused)) = async {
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
                        Ok::<_, String>((build_lightweight_context(&listing), focused))
                    }).await.map_err(|e| e.to_string())?
                }
                DbConn::Postgres(client) => {
                    let listing = get_table_listing(&client, &active_schema).await?;
                    let focused = if let Some(ref tbl) = active_table {
                        get_focused_schema_context(&client, &active_schema, tbl).await.ok()
                    } else { None };
                    Ok((build_lightweight_context(&listing), focused))
                }
            }
        }.await {
            request.schema_context = ctx;
            active_table_detail = focused;
        }
    }

    let (system_prompt, turn_context) = build_ai_prompts(&request, active_table_detail.as_deref());
    let user_message = with_context(&request.prompt, turn_context.as_deref());
    let mut full_content = String::new();
    let mut usage = crate::types::TokenUsage::default();
    let has_db = request.connection_id.is_some();
    let conn_id = request.connection_id.clone().unwrap_or_default();
    let session_id = request.session_id.clone().unwrap_or_default();
    let model_id = format!("{}/{}", request.provider, request.model.as_deref().unwrap_or_default());

    // Load thread history from DB, then record this turn from the prompt on.
    let app_db: State<'_, AppDb> = app.state();
    let db_messages = if !session_id.is_empty() {
        app_db.load_thread_messages(&session_id).unwrap_or_default()
    } else {
        Vec::new()
    };
    let msg_idx = db_messages.last().map_or(0, |m| m.idx + 1);
    if !session_id.is_empty() {
        let _ = app_db.set_session_model(&session_id, &model_id);
    }
    let recorder = {
        let (app, session_id, model_id) = (app.clone(), session_id.clone(), model_id.clone());
        crate::recorder::TurnRecorder::new(msg_idx, move |idx, role, blocks| {
            if !session_id.is_empty() {
                persist_llm_message(&app.state::<AppDb>(), &session_id, idx, role, &model_id, blocks);
            }
        })
        .shared()
    };
    recorder.lock().unwrap().prompt(&request.prompt, turn_context.as_deref());

    let history = history_to_openai(&db_messages);

    log::info!("[AI] Starting stream: provider={}, has_db={}, history_len={}", request.provider, has_db, history.len());

    // Claude Code, Codex and the ACP agents keep the conversation themselves: resume
    // the stored provider session when it is this provider's. Otherwise (first turn,
    // provider switch, fork) start one and send the transcript. OpenAI-compatible
    // endpoints get the full history every turn.
    let provider = request.provider.clone();
    let native = provider == "claude-cli" || crate::agents::is_generic_agent(&provider);
    let stored_ref = if session_id.is_empty() { None } else { app_db.provider_session_ref(&session_id).ok().flatten() };
    let mut resume: Option<String> = stored_ref.as_deref()
        .and_then(|r| r.strip_prefix(provider.as_str())?.strip_prefix(':'))
        .filter(|_| native)
        .map(str::to_string);

    let result: Result<Option<String>, String> = loop {
    let attempt: Result<Option<String>, String> = match provider.as_str() {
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
                &mut usage,
                has_db,
                request.model.as_deref(),
                resume.as_deref(),
                &recorder,
            )
            .await
            .map(Some)
        }
        p if crate::agents::is_generic_agent(p) => {
            let (prompt, session) = match resume.as_deref() {
                Some(id) => (user_message.clone(), crate::agents::Session::Resume(id)),
                None => (with_transcript(&db_messages, &user_message), crate::agents::Session::Start),
            };
            let conn = has_db.then_some(conn_id.as_str());
            run_agent(&app, p, request.model.as_deref(), conn, Some(&on_event), &system_prompt, &prompt, session, Some(&recorder))
                .await
                .map(|reply| {
                    full_content.push_str(&reply.text);
                    usage = reply.usage;
                    reply.session
                })
        }
        _ => {
            let openai: Result<(), String> = {
            let base = request
                .base_url
                .clone()
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string());
            let model = request
                .model
                .clone()
                .unwrap_or_else(|| "gpt-4o".to_string());
            let mut messages = vec![serde_json::json!({"role": "system", "content": &system_prompt})];
            messages.extend(history.iter().cloned());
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
                        "temperature": 0.3,
                        "stream_options": {"include_usage": true}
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
                            if json["usage"].is_object() {
                                usage += crate::types::TokenUsage::openai(&json["usage"]);
                            }

                            let choice = &json["choices"][0];
                            if let Some(fr) = choice["finish_reason"].as_str() {
                                finish_reason = fr.to_string();
                            }
                            let delta = &choice["delta"];
                            if let Some(t) = reasoning_delta(delta) {
                                recorder.lock().unwrap().thinking(t);
                            }
                            if let Some(t) = delta["content"].as_str() {
                                if !t.is_empty() {
                                    round_content.push_str(t);
                                    full_content.push_str(t);
                                    recorder.lock().unwrap().text(t);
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
                            recorder.lock().unwrap().tool_use(tool_call_id, tool_name, tool_input.clone());
                            let tool_start = std::time::Instant::now();
                            let tool_result = execute_tool(&app, &db, &conn_id, tool_name, &tool_input, &on_event).await;
                            let tool_elapsed = tool_start.elapsed().as_millis();
                            let is_error = tool_result.is_err();
                            let result_text = tool_result.unwrap_or_else(|e| {
                                log::error!("[AI] Tool '{}' failed after {}ms: {}", tool_name, tool_elapsed, e);
                                format!("Error: {}", e)
                            });
                            recorder.lock().unwrap().tool_result(tool_call_id, &result_text, is_error);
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
                    "temperature": 0.3,
                    "stream_options": {"include_usage": true}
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
                stream_sse(&mut resp, &on_event, &mut full_content, &mut usage, &recorder, |json| {
                    json["choices"][0]["delta"]["content"].as_str()
                }).await
            }
            };
            openai.map(|()| None)
        }
    };
    match attempt {
        // A provider session that is gone (deleted, expired, from another install) fails
        // before producing anything: start a fresh one with the transcript instead.
        Err(e) if resume.is_some() && full_content.is_empty() && recorder.lock().unwrap().idle() => {
            log::warn!("[AI] Resuming the {} session failed ({}); starting fresh with the transcript", provider, e);
            resume = None;
            usage = Default::default();
        }
        other => break other,
    }
    };

    recorder.lock().unwrap().flush();

    match result {
        Ok(provider_session) => {
            if !session_id.is_empty() {
                let r = provider_session.map(|id| format!("{}:{}", provider, id));
                let _ = app_db.set_provider_session_ref(&session_id, r.as_deref());
            }
            let sql = extract_sql_from_response(&full_content);
            log::info!("[AI] Stream finished successfully ({} chars, sql={})", full_content.len(), sql.is_some());
            if !session_id.is_empty() {
                // Turn totals go on the turn's last assistant message.
                let last = app_db.load_thread_messages(&session_id).ok()
                    .and_then(|m| m.into_iter().rev().find(|m| m.idx > msg_idx && m.role == "assistant"));
                if let Some(m) = last {
                    let _ = app_db.set_message_duration(&m.uid, started.elapsed().as_millis() as i64);
                    let _ = app_db.update_message_usage(&m.uid, &usage);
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
pub async fn ai_chat_title(request: AiChatTitleRequest) -> Result<String, String> {
    let system_prompt = "You title chat conversations about a database. Given the user's first \
         message, return ONLY a short title (2-6 words, no quotes, no trailing punctuation). \
         Examples: 'Sales dashboard from report_demo', 'Slow orders query', 'Add index on users email'.";
    let user_message = format!("Title this message:\n{}", truncate_utf8(&request.message, 4000));
    let name = call_ai_simple(
        &reqwest::Client::new(),
        &request.provider,
        &request.api_key,
        request.model.as_deref(),
        request.base_url.as_deref(),
        system_prompt,
        &user_message,
    )
    .await?;
    Ok(name.trim().trim_matches('"').trim_matches('\'').trim().to_string())
}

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

        p if crate::agents::is_generic_agent(p) => {
            let prompt = format!(
                "{}\n\nUse the available tools to investigate the database schema, then respond with ONLY a JSON object \
                 containing \"sql\" and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
                user_message
            );
            let text = run_agent(&app, p, request.model.as_deref(), Some(conn_id.as_str()), None, &system_prompt, &prompt, crate::agents::Session::Ephemeral, None).await?.text;
            parse_generate_fallback(&text)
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

    let mcp_key = if has_db {
        let noop_channel = tauri::ipc::Channel::<AiStreamEvent>::new(|_| Ok(()));
        register_conversation(
            &conversations,
            McpConversationContext {
                connection_id: connection_id.to_string(),
                on_event: noop_channel,
                app_handle: app.clone(),
                recorder: None,
            },
        )
        .await
    } else {
        String::new()
    };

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
        .arg("--disable-slash-commands")
        .arg("--max-turns").arg("30")
        .arg("--json-schema")
        .arg(r#"{"type":"object","properties":{"sql":{"type":"string"},"explanation":{"type":"string"}},"required":["sql","explanation"]}"#);

    if let Some(m) = model {
        if !m.is_empty() {
            cmd.arg("--model").arg(m);
        }
    }

    if has_db {
        let config_path = write_mcp_config(&mcp_addr, &mcp_key)?;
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
        unregister_conversation(&conversations, &mcp_key).await;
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
        "claude-cli" => {
            call_claude_cli_simple(system_prompt, user_message, model).await
        }
        p if crate::agents::is_generic_agent(p) => {
            crate::agents::run(p, model, system_prompt, user_message, None, None, crate::agents::Session::Ephemeral, None).await.map(|r| r.text)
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

/// Run a non-Claude CLI agent turn, exposing the connection's MCP tools when
/// `connection_id` is set. Tool calls and results stream from the MCP server.
async fn run_agent(
    app: &AppHandle,
    provider: &str,
    model: Option<&str>,
    connection_id: Option<&str>,
    on_event: Option<&Channel<AiStreamEvent>>,
    system_prompt: &str,
    prompt: &str,
    session: crate::agents::Session<'_>,
    recorder: Option<&crate::recorder::SharedRecorder>,
) -> Result<crate::agents::Reply, String> {
    let Some(conn) = connection_id else {
        return crate::agents::run(provider, model, system_prompt, prompt, None, on_event, session, recorder).await;
    };
    let mcp_state: tauri::State<'_, McpServerState> = app.state();
    let conversations = mcp_state.conversations.clone();
    let key = register_conversation(
        &conversations,
        McpConversationContext {
            connection_id: conn.to_string(),
            on_event: on_event.cloned().unwrap_or_else(|| Channel::new(|_| Ok(()))),
            app_handle: app.clone(),
            recorder: recorder.cloned(),
        },
    )
    .await;
    let url = format!("http://{}/mcp/{}", mcp_state.addr, key);
    let result = crate::agents::run(provider, model, system_prompt, prompt, Some(&url), on_event, session, recorder).await;
    unregister_conversation(&conversations, &key).await;
    result
}

// ─── Claude CLI Provider ───

fn find_claude_binary() -> Result<String, String> {
    crate::agents::find_binary("claude")
        .ok_or_else(|| "Claude Code CLI not found. Install it from https://code.claude.com".to_string())
}

/// Write a temporary MCP config file for this session.
fn write_mcp_config(mcp_addr: &std::net::SocketAddr, key: &str) -> Result<std::path::PathBuf, String> {
    let config = serde_json::json!({
        "mcpServers": {
            "selekt": {
                "type": "http",
                "url": format!("http://{}/mcp/{}", mcp_addr, key)
            }
        }
    });

    let tmp_dir = std::env::temp_dir().join("selekt-mcp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed to create temp dir: {}", e))?;
    let config_path = tmp_dir.join(format!("mcp-{}.json", key));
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
    usage: &mut crate::types::TokenUsage,
    has_db: bool,
    model: Option<&str>,
    resume: Option<&str>,
    recorder: &crate::recorder::SharedRecorder,
) -> Result<String, String> {
    let record = |f: &dyn Fn(&mut crate::recorder::TurnRecorder)| f(&mut recorder.lock().unwrap());
    let claude_path = find_claude_binary()?;
    log::info!("[AI] Claude CLI binary: {}", claude_path);

    let mcp_state: tauri::State<'_, McpServerState> = app.state();
    let mcp_addr = mcp_state.addr;
    let conversations = mcp_state.conversations.clone();

    // Register conversation context so MCP server can dispatch UI actions
    let mcp_key = if has_db {
        register_conversation(
            &conversations,
            McpConversationContext {
                connection_id: connection_id.to_string(),
                on_event: on_event.clone(),
                app_handle: app.clone(),
                recorder: None,
            },
        )
        .await
    } else {
        String::new()
    };

    // A resumed session already holds the history; a new one gets the transcript.
    let effective_message = match resume {
        Some(_) => user_message.to_string(),
        None => with_transcript(db_messages, user_message),
    };
    let mut claude_session = resume.map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::now_v7().to_string());

    let mut cmd = tokio::process::Command::new(&claude_path);
    cmd.current_dir(crate::agents::work_dir())
        .arg("-p")
        .arg(&effective_message)
        .arg("--system-prompt")
        .arg(system_prompt)
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages")
        .arg(if resume.is_some() { "--resume" } else { "--session-id" })
        .arg(&claude_session)
        .arg("--disable-slash-commands")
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
        let mcp_config_path = write_mcp_config(&mcp_addr, &mcp_key)?;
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

    log::info!("[AI] Spawning Claude CLI: {} -p <msg> --system-prompt <prompt> --output-format stream-json {} {} --disable-slash-commands --max-turns 50 --tools ''{}{}",
        claude_path,
        if resume.is_some() { "--resume" } else { "--session-id" },
        claude_session,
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
                // Each event carries complete blocks in stream order.
                for block in json["message"]["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str().unwrap_or("") {
                        "text" => {
                            let text = block["text"].as_str().unwrap_or("");
                            assistant_text_full.push_str(text);
                            // Record and (as a fallback) display only the prose,
                            // never the raw `<function_calls>` tool-call markup.
                            let (prose, _) = strip_tool_call_xml(text);
                            if !streamed_any_text && !prose.is_empty() {
                                full_content.push_str(&prose);
                                let _ = on_event.send(AiStreamEvent::Delta { content: prose.clone() });
                            }
                            if !prose.trim().is_empty() {
                                record(&|r| r.text(&prose));
                            }
                        }
                        "thinking" => {
                            let thinking = block["thinking"].as_str().unwrap_or("");
                            let sig = block["signature"].as_str().unwrap_or("");
                            record(&|r| r.signed_thinking(thinking, sig));
                        }
                        "redacted_thinking" => record(&|r| r.raw("redacted_thinking", serde_json::json!({"data": block["data"]}))),
                        "tool_use" => {
                            let name = block["name"].as_str().unwrap_or("unknown");
                            let name = name.strip_prefix("mcp__selekt__").unwrap_or(name);
                            record(&|r| r.tool_use(block["id"].as_str().unwrap_or(""), name, block["input"].clone()));
                        }
                        _ => {}
                    }
                }
            }

            "user" => {
                // Tool results, keyed by the tool_use id they answer.
                for block in json["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let content = match &block["content"] {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Array(parts) => parts.iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        other => other.to_string(),
                    };
                    let id = block["tool_use_id"].as_str().unwrap_or("");
                    let is_error = block["is_error"].as_bool().unwrap_or(false);
                    record(&|r| r.tool_result(id, &content, is_error));
                }
            }

            "result" => {
                let subtype = json["subtype"].as_str().unwrap_or("");
                log::info!("[AI] Claude CLI result: subtype={}", subtype);
                *usage += crate::types::TokenUsage::anthropic(&json["usage"]);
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
            }

            "system" => {
                // system/init, system/api_retry, etc.
                let subtype = json["subtype"].as_str().unwrap_or("");
                if subtype == "api_retry" {
                    let _ = on_event.send(AiStreamEvent::Thinking);
                }
                if let Some(id) = json["session_id"].as_str().filter(|_| subtype == "init") {
                    claude_session = id.to_string();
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
            for (name, input) in &text_tool_calls {
                let tool_id = format!("txt-{}", uuid::Uuid::now_v7());
                record(&|r| r.tool_use(&tool_id, name, input.clone()));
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
                record(&|r| r.tool_result(&tool_id, &result, result.starts_with("Error: ")));
            }
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_output = stderr_task.await.unwrap_or_default();

    // Clean up conversation registration
    if has_db {
        unregister_conversation(&conversations, &mcp_key).await;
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

    Ok(claude_session)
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
        .arg("--no-session-persistence")
        .arg("--disable-slash-commands");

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
fn build_lightweight_context(listing: &str) -> String {
    format!(
        "TABLES IN DATABASE (use describe_table for column details):\n{}\n",
        listing.trim()
    )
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
    model_id: Option<String>,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db.create_session(&id, &connection_id, model_id.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_fork_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    message_uid: String,
) -> Result<crate::app_db::ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    app_db.fork_session(&id, &session_id, &message_uid).map_err(|e| e.to_string())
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
pub async fn chat_set_session_model(
    app_db: State<'_, AppDb>,
    session_id: String,
    model_id: String,
) -> Result<(), String> {
    app_db.set_session_model(&session_id, &model_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_archive_session(
    app_db: State<'_, AppDb>,
    session_id: String,
    archived: bool,
) -> Result<(), String> {
    app_db.archive_session(&session_id, archived).map_err(|e| e.to_string())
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
                .arg("--disable-slash-commands")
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

        p if crate::agents::is_generic_agent(p) => {
            let prompt = format!(
                "{}\n\nRespond with ONLY a JSON object containing \"sql\" (the full SELECT query) \
                 and \"explanation\" fields. No markdown, no code fences, just raw JSON.",
                user_message
            );
            let text = crate::agents::run(p, request.model.as_deref(), &system_prompt, &prompt, None, None, crate::agents::Session::Ephemeral, None).await?.text;
            parse_filter_fallback(&text)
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
    tunnels: State<'_, crate::SshTunnels>,
    tunnel_id: String,
    connection_id: String,
    ssh_config: crate::types::SshConfig,
    target_host: String,
    target_port: u16,
) -> Result<u16, String> {
    use std::net::TcpListener;
    use tokio::io::AsyncReadExt;
    use tokio::process::Command;

    let local_port = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to find free port: {}", e))?
        .local_addr()
        .map_err(|e| format!("Failed to get local address: {}", e))?
        .port();

    let mut args = vec![
        "-N".to_string(),
        "-L".to_string(),
        format!("{}:{}:{}", local_port, target_host, target_port),
        "-p".to_string(),
        ssh_config.port.to_string(),
        "-o".to_string(), "StrictHostKeyChecking=accept-new".to_string(),
        "-o".to_string(), "ExitOnForwardFailure=yes".to_string(),
        "-o".to_string(), "ConnectTimeout=10".to_string(),
    ];

    let mut cmd = Command::new("ssh");
    if ssh_config.auth_method == "password" {
        let password = match ssh_config.password.clone().filter(|p| !p.is_empty()) {
            Some(pw) => pw,
            None => keyring::Entry::new("com.selekt.desktop", &format!("ssh:{connection_id}"))
                .and_then(|e| e.get_password())
                .map_err(|_| "No SSH password stored for this connection".to_string())?,
        };
        let exe = std::env::current_exe().map_err(|e| format!("Failed to locate app binary: {e}"))?;
        cmd.env("SSH_ASKPASS", exe)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env(crate::ASKPASS_ENV, password);
        args.extend([
            "-o", "PreferredAuthentications=password,keyboard-interactive",
            "-o", "NumberOfPasswordPrompts=1",
        ].map(String::from));
    } else if let Some(key_path) = ssh_config.key_path.as_ref().filter(|k| !k.is_empty()) {
        args.push("-i".to_string());
        args.push(key_path.clone());
    }
    args.push(format!("{}@{}", ssh_config.user, ssh_config.host));

    let mut child = cmd
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to start SSH tunnel: {}", e))?;

    // ssh only listens on the forwarded port after authenticating, so poll it.
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let mut stderr = String::new();
            if let Some(mut pipe) = child.stderr.take() {
                let _ = pipe.read_to_string(&mut stderr).await;
            }
            return Err(format!("SSH tunnel failed ({status}): {}", stderr.trim()));
        }
        if tokio::net::TcpStream::connect(("127.0.0.1", local_port)).await.is_ok() {
            tunnels.0.lock().unwrap().insert(tunnel_id, child);
            return Ok(local_port);
        }
        if Instant::now() > deadline {
            let _ = child.kill().await;
            return Err("SSH tunnel timed out".to_string());
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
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
    let id = uuid::Uuid::now_v7().to_string();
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
    let id = uuid::Uuid::now_v7().to_string();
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

// ── Reports ────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn report_list(
    app_db: State<'_, AppDb>,
    connection_id: String,
) -> Result<Vec<crate::app_db::ReportSummary>, String> {
    app_db.list_reports(&connection_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn report_get(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<crate::app_db::ReportRow, String> {
    app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or_else(|| "Report not found".into())
}

#[tauri::command]
pub async fn report_run(
    app_db: State<'_, AppDb>,
    db: State<'_, SharedDbManager>,
    id: String,
    filter_values: serde_json::Value,
) -> Result<crate::app_db::ReportRow, String> {
    for _ in 0..REPORT_SAVE_ATTEMPTS {
        let report = app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or("Report not found")?;
        db.lock().await.get_conn(&report.connection_id)?;
        let (result, _) = run_report(&db, &report.connection_id, &report.spec, &filter_values).await;
        if app_db
            .update_report_if_unchanged(&report, &report.title, &report.spec, &filter_values, &result)
            .map_err(|e| e.to_string())?
        {
            return app_db.get_report(&id).map_err(|e| e.to_string())?.ok_or_else(|| "Report not found".into());
        }
    }
    Err(REPORT_BUSY.into())
}

#[tauri::command]
pub async fn report_delete(app_db: State<'_, AppDb>, id: String) -> Result<(), String> {
    app_db.delete_report(&id).map_err(|e| e.to_string())
}

// ─── AI provider status ───

#[tauri::command]
pub async fn provider_status(
    provider: String,
    api_key: Option<String>,
    base_url: Option<String>,
) -> Result<crate::agents::ProviderStatus, String> {
    Ok(crate::agents::provider_status(
        &provider,
        api_key.as_deref().unwrap_or(""),
        base_url.as_deref().unwrap_or(""),
    ).await)
}

#[tauri::command]
pub async fn stop_ssh_tunnel(tunnels: State<'_, crate::SshTunnels>, tunnel_id: String) -> Result<(), String> {
    tunnels.0.lock().unwrap().remove(&tunnel_id);
    Ok(())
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
    if let Some(pw) = password {
        keychain_store(&format!("conn:{}", connection.id), &pw)?;
    }
    if let Some(pw) = connection.ssh_config.as_ref().and_then(|s| s.password.as_deref()).filter(|p| !p.is_empty()) {
        keychain_store(&format!("ssh:{}", connection.id), pw)?;
    }
    app_db.save_connection(&connection).map_err(|e| e.to_string())
}

/// Stores a secret and confirms it reads back through a fresh entry, so a
/// non-persistent backend never counts as success.
fn keychain_store(key: &str, value: &str) -> Result<(), String> {
    keyring::Entry::new("com.selekt.desktop", key)
        .and_then(|e| e.set_password(value))
        .map_err(|e| format!("Keychain error: {e}"))?;
    match keyring::Entry::new("com.selekt.desktop", key).and_then(|e| e.get_password()) {
        Ok(got) if got == value => Ok(()),
        _ => Err("Keychain did not keep the password".to_string()),
    }
}

/// Moves passwords from the legacy column into the keychain, then drops the column.
/// If any move fails the column stays (unread by the app) and the move retries next launch.
pub fn move_passwords_to_keychain(app_db: &AppDb) {
    let Ok(rows) = app_db.legacy_passwords() else { return };
    match rows.iter().try_for_each(|(id, pw)| keychain_store(&format!("conn:{id}"), pw)) {
        Ok(()) => if let Err(e) = app_db.drop_password_column() {
            log::error!("[DB] Failed to drop connections.password: {e}");
        },
        Err(e) => log::error!("[DB] Keeping connections.password until keychain works: {e}"),
    }
}

#[tauri::command]
pub async fn delete_stored_connection(
    app_db: State<'_, AppDb>,
    id: String,
) -> Result<(), String> {
    app_db.delete_connection(&id).map_err(|e| e.to_string())?;

    for key in [format!("conn:{id}"), format!("ssh:{id}")] {
        if let Ok(entry) = keyring::Entry::new("com.selekt.desktop", &key) {
            let _ = entry.delete_credential();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_connection_password(id: String) -> Result<String, String> {
    let entry = keyring::Entry::new("com.selekt.desktop", &format!("conn:{id}"))
        .map_err(|e| format!("Keychain error: {e}"))?;
    match entry.get_password() {
        Ok(pw) => Ok(pw),
        Err(keyring::Error::NoEntry) => Err("No password stored".to_string()),
        Err(e) => Err(format!("Keychain error: {e}")),
    }
}

#[tauri::command]
pub async fn connection_groups(
    app_db: State<'_, AppDb>,
) -> Result<std::collections::HashMap<String, String>, String> {
    app_db.connection_groups().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_connection_group(
    app_db: State<'_, AppDb>,
    connection_id: String,
    group: String,
) -> Result<(), String> {
    app_db.set_connection_group(&connection_id, &group).map_err(|e| e.to_string())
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
                    JOIN pg_namespace fn ON fn.oid = fc.relnamespace
                    CROSS JOIN LATERAL unnest(con.conkey, con.confkey) WITH ORDINALITY AS k(num, fnum, ord)
                    JOIN pg_attribute att  ON att.attrelid  = t.oid  AND att.attnum = k.num
                    JOIN pg_attribute fatt ON fatt.attrelid = fc.oid AND fatt.attnum = k.fnum
                    WHERE con.contype = 'f'
                      AND n.nspname  = $1
                    ORDER BY t.relname, con.conname, k.ord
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

#[cfg(test)]
mod report_tests {
    use super::{apply_filters, filter_literal};
    use std::collections::HashMap;

    #[test]
    fn error_position_is_human_readable() {
        use tokio_postgres::error::ErrorPosition;
        assert_eq!(super::format_error_position(&ErrorPosition::Original(15)), "character 15");
        assert_eq!(
            super::format_error_position(&ErrorPosition::Internal { position: 3, query: "SELECT x".into() }),
            "character 3 of internal query: SELECT x"
        );
    }

    #[test]
    fn block_ids_are_random_and_stable() {
        use super::{ensure_block_ids, is_block_id};
        let mut spec = serde_json::json!({"blocks": [
            {"type": "kpi"}, {"id": "b1", "type": "chart"}, {"id": "k7q2xf", "type": "table"}, {"id": "k7q2xf", "type": "map"}
        ]});
        assert!(ensure_block_ids(&mut spec));
        let ids: Vec<String> = spec["blocks"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap().to_string()).collect();
        assert!(ids.iter().all(|id| is_block_id(id)), "{ids:?}");
        assert_eq!(ids[2], "k7q2xf");
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), 4);
        assert!(!ensure_block_ids(&mut spec));
    }

    #[test]
    fn report_ops_target_blocks_by_id() {
        use super::{apply_report_ops, is_block_id};
        let spec = serde_json::json!({"title": "T", "blocks": [
            {"id": "aaaaaa", "type": "kpi", "title": "Revenue", "sql": "a"},
            {"id": "bbbbbb", "type": "chart", "title": "Trend", "sql": "b", "stacked": true},
            {"id": "cccccc", "type": "table", "sql": "c"}
        ]});
        let ops = serde_json::json!([
            {"op": "update", "id": "bbbbbb", "block": {"title": "Weekly trend", "stacked": null, "id": "zzz"}},
            {"op": "add", "after": "aaaaaa", "block": {"id": "b2", "type": "markdown", "text": "hi"}},
            {"op": "move", "id": "cccccc", "before": "aaaaaa"},
            {"op": "remove", "id": "aaaaaa"},
            {"op": "set_title", "title": "New"}
        ]);
        let out = apply_report_ops(&spec, ops.as_array().unwrap()).unwrap();
        let blocks = out["blocks"].as_array().unwrap();
        let ids: Vec<&str> = blocks.iter().map(|b| b["id"].as_str().unwrap()).collect();
        assert_eq!((ids[0], ids[2]), ("cccccc", "bbbbbb"));
        assert!(is_block_id(ids[1]) && ids[1] != "b2", "added block gets a server id, got {}", ids[1]);
        assert_eq!(blocks[2]["title"], "Weekly trend");
        assert!(blocks[2].get("stacked").is_none());
        assert_eq!(blocks[1]["text"], "hi");
        assert_eq!(out["title"], "New");

        let typo = serde_json::json!([{"op": "remove", "id": "bbbbbb"}, {"op": "remove", "id": "aaaaab"}]);
        let err = apply_report_ops(&spec, typo.as_array().unwrap()).unwrap_err();
        assert!(err.contains("op 1 (remove)") && err.contains("aaaaab"), "{err}");
    }

    #[test]
    fn tool_definitions_are_valid_json() {
        for tools in [super::AI_TOOLS_OPENAI, super::AI_TOOLS_ANTHROPIC] {
            serde_json::from_str::<Vec<serde_json::Value>>(tools).unwrap();
        }
    }

    #[test]
    fn filters_become_escaped_literals() {
        let mut lits = HashMap::new();
        lits.insert("region".to_string(), filter_literal("select", &serde_json::json!("O'Hare")));
        lits.insert("min".to_string(), filter_literal("number", &serde_json::json!("5; DROP TABLE x")));
        lits.insert("start".to_string(), filter_literal("date", &serde_json::json!("")));
        assert_eq!(
            apply_filters("WHERE r = {{ region }} AND n > {{min}} AND d >= {{start}} AND {{other}}", &lits),
            "WHERE r = 'O''Hare' AND n > NULL AND d >= NULL AND {{other}}"
        );
        assert_eq!(filter_literal("number", &serde_json::json!(42)), "42");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(schema: &str, table: Option<&str>) -> AiRequest {
        AiRequest {
            prompt: "count users".into(),
            schema_context: "TABLES IN DATABASE: users".into(),
            current_query: Some("select 1".into()),
            error_message: None,
            query_result_preview: Some(String::new()),
            active_view: Some("content".into()),
            active_table: table.map(Into::into),
            active_schema: Some(schema.into()),
            session_id: None,
            connection_id: None,
            provider: "claude-cli".into(),
            api_key: String::new(),
            model: None,
            base_url: None,
            db_type: "postgres".into(),
        }
    }

    #[test]
    fn system_prompt_ignores_what_the_user_is_viewing() {
        let (sys_a, ctx_a) = build_ai_prompts(&request("public", Some("users")), Some("CREATE TABLE users ()"));
        let (sys_b, ctx_b) = build_ai_prompts(&request("sales", None), None);
        let (user_a, user_b) = (with_context("count users", ctx_a.as_deref()), with_context("count users", ctx_b.as_deref()));
        assert_eq!(sys_a, sys_b, "cacheable across turns");
        assert!(user_a.starts_with("count users\n\n<context>\nSelected schema: public\n\nViewing: content (table: users)"), "{user_a}");
        assert!(user_a.contains("CREATE TABLE users ()") && user_a.contains("```sql\nselect 1\n```"));
        assert!(!user_a.contains("results"), "empty fields are skipped");
        assert!(user_b.contains("Selected schema: sales\n\nViewing: content\n\n"), "{user_b}");
    }

    #[test]
    fn recorded_turn_replays_as_sent() {
        let db = std::sync::Arc::new(AppDb::open(std::path::Path::new(":memory:")).unwrap());
        db.save_connection(&crate::app_db::StoredConnection {
            id: "c".into(), name: "n".into(), host: String::new(), port: 5432, database: String::new(),
            username: String::new(), ssl_mode: "prefer".into(), color: None, db_type: "postgres".into(),
            file_path: None, ssh_config: None,
        }).unwrap();
        db.create_session("s", "c", None).unwrap();
        let sink_db = db.clone();
        let mut r = crate::recorder::TurnRecorder::new(0, move |idx, role, blocks| {
            persist_llm_message(&sink_db, "s", idx, role, "openai/m", blocks);
        });
        r.prompt("count users", Some("Selected schema: public"));
        r.thinking("plan");
        r.text("Checking.");
        r.tool_use("call_1", "run_sql", serde_json::json!({"sql": "select count(*) from users"}));
        r.tool_result("call_1", "42", false);
        r.text("There are 42 users.");
        drop(r);

        let rows = db.load_thread_messages("s").unwrap();
        let kinds: Vec<Vec<&str>> = rows.iter().map(|m| m.contents.iter().map(|c| c.content_type.as_str()).collect()).collect();
        assert_eq!(kinds, [vec!["text", "context"], vec!["thinking", "text", "tool_use"], vec!["tool_result"], vec!["text"]]);

        let openai = history_to_openai(&rows);
        assert_eq!(openai[0]["content"], with_context("count users", Some("Selected schema: public")));
        assert_eq!(openai[1]["content"], "Checking.");
        assert_eq!(openai[1]["tool_calls"][0]["id"], "call_1");
        assert_eq!(openai[2], serde_json::json!({"role": "tool", "tool_call_id": "call_1", "content": "42"}));
        assert_eq!(openai[3]["content"], "There are 42 users.");
        assert_eq!(openai.len(), 4);

        let transcript = with_transcript(&rows, "next");
        assert!(transcript.contains("count users") && transcript.contains("[Tool result: 42]"));
        assert!(!transcript.contains("plan") && !transcript.contains("Selected schema"), "no thinking or stale context");
    }
}
