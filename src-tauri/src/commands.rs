use std::time::Instant;
use rust_decimal::Decimal;
use tauri::ipc::Channel;
use tauri::State;
use tauri::AppHandle;

use crate::app_db::{AppDb, ChatMessage};
use crate::db::SharedDbManager;
use crate::types::*;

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
        "inet" | "cidr" | "macaddr" | "macaddr8" => {
            row.get::<_, Option<String>>(i)
        }
        "interval" => row.get::<_, Option<String>>(i),
        "_int4" | "_int8" | "_text" | "_varchar" | "_bool" | "_float4" | "_float8" => {
            row.get::<_, Option<String>>(i)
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
    let base_str = format!("{} connect_timeout=5", build_conn_str(&config));

    let start = Instant::now();

    if config.ssl_mode == "disable" {
        let (client, conn) = tokio_postgres::connect(&base_str, tokio_postgres::NoTls)
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        tokio::spawn(async move { conn.await.ok(); });
        let row = client.query_one("SELECT version()", &[]).await.map_err(|e| e.to_string())?;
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
        let row = client.query_one("SELECT version()", &[]).await.map_err(|e| e.to_string())?;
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
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    let rows = client
        .query(
            "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
            &[],
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(rows.iter().map(|r| r.get::<_, String>(0)).collect())
}

#[tauri::command]
pub async fn switch_database(
    db: State<'_, SharedDbManager>,
    config: ConnectionConfig,
) -> Result<bool, String> {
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
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    let rows = client
        .query(
            "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name",
            &[],
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(rows
        .iter()
        .map(|r| {
            let name: String = r.get(0);
            let is_system = name.starts_with("pg_") || name == "information_schema";
            SchemaInfo { name, is_system }
        })
        .collect())
}

#[tauri::command]
pub async fn get_tables(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<TableInfo>, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    let rows = client
        .query(
            r#"
            SELECT
                t.table_schema,
                t.table_name,
                t.table_type,
                COALESCE(
                    (SELECT reltuples::bigint FROM pg_class c
                     JOIN pg_namespace n ON n.oid = c.relnamespace
                     WHERE c.relname = t.table_name AND n.nspname = t.table_schema),
                    0
                ) as row_estimate
            FROM information_schema.tables t
            WHERE t.table_schema = $1
            ORDER BY t.table_type, t.table_name
            "#,
            &[&schema],
        )
        .await
        .map_err(|e| e.to_string())?;

    Ok(rows
        .iter()
        .map(|r| TableInfo {
            schema: r.get(0),
            name: r.get(1),
            table_type: r.get(2),
            row_count_estimate: r.get(3),
        })
        .collect())
}

#[tauri::command]
pub async fn get_columns(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ColumnDetail>, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
                SELECT ku.column_name
                FROM information_schema.table_constraints tc
                JOIN information_schema.key_column_usage ku
                    ON tc.constraint_name = ku.constraint_name
                    AND tc.table_schema = ku.table_schema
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
        .map_err(|e| e.to_string())?;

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

#[tauri::command]
pub async fn get_indexes(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<IndexInfo>, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
        .map_err(|e| e.to_string())?;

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

#[tauri::command]
pub async fn get_constraints(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<Vec<ConstraintInfo>, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
                AND tc.constraint_type = 'FOREIGN KEY'
            LEFT JOIN pg_constraint pgc
                ON pgc.conname = tc.constraint_name
            WHERE tc.table_schema = $1 AND tc.table_name = $2
            GROUP BY tc.constraint_name, tc.constraint_type, ccu.table_schema, ccu.table_name, pgc.oid
            ORDER BY tc.constraint_type, tc.constraint_name
            "#,
            &[&schema, &table],
        )
        .await
        .map_err(|e| e.to_string())?;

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

#[tauri::command]
pub async fn get_functions(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
) -> Result<Vec<FunctionInfo>, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
        .map_err(|e| e.to_string())?;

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

// ─── Query Execution ───

#[tauri::command]
pub async fn execute_query(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
) -> Result<QueryResult, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
            .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;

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

#[tauri::command]
pub async fn get_table_data(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    request: TableDataRequest,
) -> Result<QueryResult, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
        .map_err(|e| e.to_string())?;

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

#[tauri::command]
pub async fn get_row_count(
    db: State<'_, SharedDbManager>,
    connection_id: String,
    schema: String,
    table: String,
) -> Result<i64, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    // Fast path: use pg_class estimate to avoid full table scan on large tables.
    // reltuples is maintained by ANALYZE/VACUUM and is accurate enough for UI display.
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

    // Small table or no stats yet — exact count is fast enough
    let sql = format!(
        "SELECT COUNT(*) FROM \"{}\".\"{}\"",
        schema.replace('"', "\"\""),
        table.replace('"', "\"\""),
    );

    let row = client
        .query_one(&sql as &str, &[])
        .await
        .map_err(|e| e.to_string())?;

    let count: i64 = row.get(0);
    Ok(count)
}

// ─── AI Assistance (streaming) ───

fn build_ai_prompts(request: &AiRequest) -> (String, String, Vec<serde_json::Value>) {
    let mut system_parts = format!(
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
           and seeing past the literal question to the metric the user actually wants.\n\n\
         DATABASE SCHEMA:\n{}",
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

    let mut history: Vec<serde_json::Value> = Vec::new();
    if let Some(ref conv) = request.conversation_history {
        for msg in conv {
            if !msg.content.is_empty() {
                history.push(serde_json::json!({"role": msg.role, "content": msg.content}));
            }
        }
    }

    (system_parts, user_message, history)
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

const AI_TOOLS_ANTHROPIC: &str = r#"[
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

async fn execute_tool(
    app: &AppHandle,
    db: &SharedDbManager,
    connection_id: &str,
    tool_name: &str,
    tool_input: &serde_json::Value,
    on_event: &Channel<AiStreamEvent>,
) -> Result<String, String> {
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

            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);

            let rows = client.query(sql, &[]).await.map_err(|e| e.to_string())?;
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
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);

            let rows = client.query(sql, &[]).await.map_err(|e| e.to_string())?;
            if rows.is_empty() {
                return Ok("Query returned 0 rows — nothing to export.".to_string());
            }

            let columns: Vec<String> = rows[0].columns().iter().map(|c| c.name().to_string()).collect();
            let all_rows: Vec<Vec<String>> = rows
                .iter()
                .map(|row| {
                    row.columns().iter().enumerate()
                        .map(|(i, col)| extract_cell(row, i, col).unwrap_or_default())
                        .collect()
                })
                .collect();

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
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            let rows = client
                .query(
                    "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
                    &[],
                )
                .await
                .map_err(|e| e.to_string())?;
            let mut out = String::from("Databases:\n");
            for row in &rows {
                let name: String = row.get(0);
                out.push_str(&format!("  {}\n", name));
            }
            Ok(out)
        }

        "list_schemas" => {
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
                .map_err(|e| e.to_string())?;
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
            let rows = client.query(&sql, &[]).await.map_err(|e| e.to_string())?;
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
            let col_rows = client.query(&col_sql, &[]).await.map_err(|e| e.to_string())?;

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
                    client.execute("BEGIN READ ONLY", &[]).await.map_err(|e| e.to_string())?;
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
            let sql = tool_input["sql"]
                .as_str()
                .ok_or("Missing sql parameter")?;
            let manager = db.lock().await;
            let client = manager.get_client(connection_id)?;
            drop(manager);
            client.execute("BEGIN READ ONLY", &[]).await.map_err(|e| e.to_string())?;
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
    let (system_prompt, user_message, history) = build_ai_prompts(&request);
    let mut full_content = String::new();
    let has_db = request.connection_id.is_some();
    let conn_id = request.connection_id.clone().unwrap_or_default();

    log::info!("[AI] Starting stream: provider={}, has_db={}, history_len={}", request.provider, has_db, history.len());

    let result: Result<(), String> = match request.provider.as_str() {
        "anthropic" => {
            let model = request
                .model
                .unwrap_or_else(|| "claude-sonnet-4-20250514".to_string());
            let mut messages = history.clone();
            messages.push(serde_json::json!({"role": "user", "content": user_message}));

            if has_db {
                let tools: serde_json::Value = serde_json::from_str(AI_TOOLS_ANTHROPIC).unwrap();
                let max_tool_rounds = 5;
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
                                    if current_block_type == "text" {
                                        current_text.clear();
                                    } else if current_block_type == "tool_use" {
                                        current_tool_name = block["name"].as_str().unwrap_or("").to_string();
                                        current_tool_id = block["id"].as_str().unwrap_or("").to_string();
                                        current_tool_input.clear();
                                    }
                                }
                                "content_block_delta" => {
                                    let delta = &json["delta"];
                                    if delta["type"] == "text_delta" {
                                        if let Some(t) = delta["text"].as_str() {
                                            current_text.push_str(t);
                                            full_content.push_str(t);
                                            let _ = on_event.send(AiStreamEvent::Delta { content: t.to_string() });
                                        }
                                    } else if delta["type"] == "input_json_delta" {
                                        if let Some(p) = delta["partial_json"].as_str() {
                                            current_tool_input.push_str(p);
                                        }
                                    }
                                }
                                "content_block_stop" => {
                                    if current_block_type == "text" {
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

                    if has_tool_use && stop_reason == "tool_use" {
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
                let max_tool_rounds = 5;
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

    let system_prompt = format!(
        "You are a PostgreSQL error fixer. Given a query and its error, return ONLY a JSON object \
         with two fields: \"fixed_sql\" containing the corrected SQL, and \"explanation\" with a \
         brief one-sentence explanation of what was wrong. No markdown, no code fences, just raw JSON.\n\n\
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
    let client = manager.get_client(&connection_id)?;
    drop(manager);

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
        .map_err(|e| e.to_string())?;

    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for row in &rows {
        let table: String = row.get(0);
        let column: String = row.get(1);
        map.entry(table).or_default().push(column);
    }

    Ok(map)
}

// ─── Schema Context for AI ───

#[tauri::command]
pub async fn get_schema_context(
    db: State<'_, SharedDbManager>,
    connection_id: String,
) -> Result<String, String> {
    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    let rows = client
        .query(
            r#"
            SELECT
                c.table_schema,
                c.table_name,
                c.column_name,
                c.data_type,
                c.is_nullable,
                c.column_default,
                CASE WHEN pk.column_name IS NOT NULL THEN 'PK' ELSE '' END as is_pk
            FROM information_schema.columns c
            LEFT JOIN (
                SELECT ku.table_schema, ku.table_name, ku.column_name
                FROM information_schema.table_constraints tc
                JOIN information_schema.key_column_usage ku
                    ON tc.constraint_name = ku.constraint_name
                    AND tc.table_schema = ku.table_schema
                WHERE tc.constraint_type = 'PRIMARY KEY'
            ) pk ON pk.table_schema = c.table_schema
                AND pk.table_name = c.table_name
                AND pk.column_name = c.column_name
            WHERE c.table_schema NOT IN ('pg_catalog', 'information_schema')
            ORDER BY c.table_schema, c.table_name, c.ordinal_position
            "#,
            &[],
        )
        .await
        .map_err(|e| e.to_string())?;

    let mut context = String::new();
    let mut current_table = String::new();

    for row in &rows {
        let schema: String = row.get(0);
        let table: String = row.get(1);
        let column: String = row.get(2);
        let dtype: String = row.get(3);
        let nullable: String = row.get(4);
        let default: Option<String> = row.get(5);
        let is_pk: String = row.get(6);

        let full_table = format!("{}.{}", schema, table);
        if full_table != current_table {
            if !current_table.is_empty() {
                context.push_str(")\n\n");
            }
            context.push_str(&format!("TABLE {} (\n", full_table));
            current_table = full_table;
        }

        let null_str = if nullable == "YES" { "NULL" } else { "NOT NULL" };
        let pk_str = if is_pk == "PK" { " PRIMARY KEY" } else { "" };
        let default_str = match default {
            Some(d) => format!(" DEFAULT {}", d),
            None => String::new(),
        };
        context.push_str(&format!(
            "  {} {} {}{}{}\n",
            column, dtype, null_str, pk_str, default_str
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
) -> Result<Vec<ChatMessage>, String> {
    app_db.get_messages(&session_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_save_message(
    app_db: State<'_, AppDb>,
    message: ChatMessage,
) -> Result<(), String> {
    app_db.save_message(&message).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_update_message(
    app_db: State<'_, AppDb>,
    message_id: String,
    content: String,
    sql: Option<String>,
    tool_calls: Option<String>,
    tool_results: Option<String>,
) -> Result<(), String> {
    app_db
        .update_message(
            &message_id,
            &content,
            sql.as_deref(),
            tool_calls.as_deref(),
            tool_results.as_deref(),
        )
        .map_err(|e| e.to_string())
}

// ─── Data Export ───

#[tauri::command]
pub async fn export_query_results(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    connection_id: String,
    sql: String,
    format: String,
) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;

    let manager = db.lock().await;
    let client = manager.get_client(&connection_id)?;
    drop(manager);

    let rows = client.query(&sql, &[]).await.map_err(|e| e.to_string())?;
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
        _ => {
            let mut csv = columns.join(",") + "\n";
            for row in &all_rows {
                let line: Vec<String> = row
                    .iter()
                    .map(|v| {
                        if v.contains(',') || v.contains('"') || v.contains('\n') {
                            format!("\"{}\"", v.replace('"', "\"\""))
                        } else {
                            v.clone()
                        }
                    })
                    .collect();
                csv.push_str(&line.join(","));
                csv.push('\n');
            }
            (csv, "csv", "CSV")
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
