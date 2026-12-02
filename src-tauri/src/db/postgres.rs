use std::collections::HashMap;
use std::time::Instant;

use rust_decimal::Decimal;
use tokio_postgres::Client;

use super::sql::{build_pk_where, escape_conn_value, escape_literal, quote_ident};
use crate::types::*;

pub(crate) fn pg_err_str(e: tokio_postgres::Error) -> String {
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

fn extract_cell(
    row: &tokio_postgres::Row,
    i: usize,
    col: &tokio_postgres::Column,
) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        extract_cell_inner(row, i, col)
    }))
    .unwrap_or_else(|_| Some(format!("(error reading {})", col.type_().name())))
}

fn extract_cell_inner(
    row: &tokio_postgres::Row,
    i: usize,
    col: &tokio_postgres::Column,
) -> Option<String> {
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
            format!(
                "\\x{}",
                v.iter().map(|b| format!("{:02x}", b)).collect::<String>()
            )
        }),
        "oid" => row.get::<_, Option<u32>>(i).map(|v| v.to_string()),
        "inet" | "cidr" => row
            .get::<_, Option<std::net::IpAddr>>(i)
            .map(|v| v.to_string()),
        "macaddr" | "macaddr8" => row
            .try_get::<_, Option<String>>(i)
            .unwrap_or(Some(format!("({})", type_name))),
        "interval" => row.get::<_, Option<String>>(i),
        t if t.starts_with('_') => {
            // Array types: try common array representations, fall back to text
            if let Ok(v) = row.try_get::<_, Option<Vec<String>>>(i) {
                v.map(|arr| format!("{{{}}}", arr.join(",")))
            } else if let Ok(v) = row.try_get::<_, Option<Vec<i64>>>(i) {
                v.map(|arr| {
                    format!(
                        "{{{}}}",
                        arr.iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
            } else if let Ok(v) = row.try_get::<_, Option<Vec<f64>>>(i) {
                v.map(|arr| {
                    format!(
                        "{{{}}}",
                        arr.iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
            } else if let Ok(v) = row.try_get::<_, Option<Vec<bool>>>(i) {
                v.map(|arr| {
                    format!(
                        "{{{}}}",
                        arr.iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
            } else if let Ok(v) = row.try_get::<_, Option<Vec<Decimal>>>(i) {
                v.map(|arr| {
                    format!(
                        "{{{}}}",
                        arr.iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
            } else {
                row.try_get::<_, Option<String>>(i)
                    .unwrap_or(Some(format!("({})", t)))
            }
        }
        _ => row
            .try_get::<_, Option<String>>(i)
            .unwrap_or(Some(format!("({})", type_name))),
    }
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

/// Run `sql` through a cursor inside a READ ONLY transaction with a statement timeout, so
/// writes are rejected and the server stops after `max_rows`.
pub(super) async fn query_readonly(
    client: std::sync::Arc<tokio::sync::Mutex<Client>>,
    sql: &str,
    max_rows: usize,
) -> Result<super::Grid, String> {
    let sql = sql.to_string();
    // Spawned so the ROLLBACK still runs if the caller is dropped mid-query.
    let result = tokio::spawn(async move {
        let client = client.lock().await;
        let result = async {
            client
                .batch_execute("BEGIN READ ONLY; SET LOCAL statement_timeout = '30s'")
                .await?;
            // Extended protocol: Postgres rejects multiple statements here, so the SQL
            // cannot COMMIT its way out of the read-only transaction.
            client
                .execute(
                    &format!("DECLARE selekt_report NO SCROLL CURSOR FOR {}", sql),
                    &[],
                )
                .await?;
            let stmt = client
                .prepare(&format!("FETCH {} FROM selekt_report", max_rows))
                .await?;
            let rows = client.query(&stmt, &[]).await?;
            Ok::<_, tokio_postgres::Error>((stmt, rows))
        }
        .await;
        client.batch_execute("ROLLBACK").await.ok();
        result
    })
    .await
    .map_err(|e| e.to_string())?;
    let (stmt, rows) = result.map_err(pg_err_str)?;
    let columns = stmt
        .columns()
        .iter()
        .map(|c| c.name().to_string())
        .collect();
    let rows = rows
        .iter()
        .map(|row| {
            row.columns()
                .iter()
                .enumerate()
                .map(|(i, col)| extract_cell(row, i, col))
                .collect()
        })
        .collect();
    Ok((columns, rows))
}

pub(super) async fn export_rows(
    client: &Client,
    sql: &str,
) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let rows = client.query(sql, &[]).await.map_err(pg_err_str)?;
    if rows.is_empty() {
        return Ok((vec![], vec![]));
    }
    let columns: Vec<String> = rows[0]
        .columns()
        .iter()
        .map(|c| c.name().to_string())
        .collect();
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
    Ok((columns, all_rows))
}

pub(super) async fn test_connection(config: &ConnectionConfig) -> Result<String, String> {
    let base_str = format!("{} connect_timeout=5", build_conn_str(config));

    let start = Instant::now();

    if config.ssl_mode == "disable" {
        let (client, conn) = tokio_postgres::connect(&base_str, tokio_postgres::NoTls)
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        tokio::spawn(async move {
            conn.await.ok();
        });
        let row = client
            .query_one("SELECT version()", &[])
            .await
            .map_err(pg_err_str)?;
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
        tokio::spawn(async move {
            conn.await.ok();
        });
        let row = client
            .query_one("SELECT version()", &[])
            .await
            .map_err(pg_err_str)?;
        let version: String = row.get(0);
        let elapsed = start.elapsed().as_millis();
        Ok(format!("{} ({}ms)", version, elapsed))
    }
}

pub(super) async fn get_databases(client: &Client) -> Result<Vec<String>, String> {
    let rows = client
        .query(
            "SELECT datname FROM pg_database WHERE datistemplate = false ORDER BY datname",
            &[],
        )
        .await
        .map_err(pg_err_str)?;
    Ok(rows.iter().map(|r| r.get::<_, String>(0)).collect())
}

pub(super) async fn get_schemas(client: &Client) -> Result<Vec<SchemaInfo>, String> {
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

pub(super) async fn get_tables(client: &Client, schema: &str) -> Result<Vec<TableInfo>, String> {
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

pub(super) async fn get_columns(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<Vec<ColumnDetail>, String> {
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

pub(super) async fn get_indexes(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<Vec<IndexInfo>, String> {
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

pub(super) async fn get_constraints(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<Vec<ConstraintInfo>, String> {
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

pub(super) async fn get_functions(
    client: &Client,
    schema: &str,
) -> Result<Vec<FunctionInfo>, String> {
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

pub(super) async fn execute_query(client: &Client, sql: &str) -> Result<QueryResult, String> {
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
        let affected = client.execute(sql, &[]).await.map_err(pg_err_str)?;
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

    let rows = client.query(sql, &[]).await.map_err(pg_err_str)?;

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

pub(super) async fn get_table_data(
    client: &Client,
    request: &TableDataRequest,
) -> Result<QueryResult, String> {
    let start = Instant::now();

    let order_clause = match (&request.sort_column, &request.sort_direction) {
        (Some(col), Some(dir)) => format!("ORDER BY {} {}", quote_ident(col), dir),
        _ => String::new(),
    };

    let where_clause = match &request.filter {
        Some(f) if !f.is_empty() => format!("WHERE {}", f),
        _ => String::new(),
    };

    let sql = format!(
        "SELECT * FROM {}.{} {} {} LIMIT {} OFFSET {}",
        quote_ident(&request.schema),
        quote_ident(&request.table),
        where_clause,
        order_clause,
        request.limit,
        request.offset,
    );

    let rows = client.query(&sql as &str, &[]).await.map_err(pg_err_str)?;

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

pub(super) async fn get_row_count(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<i64, String> {
    let estimate_sql = format!(
        "SELECT c.reltuples::bigint FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = {} AND c.relname = {}",
        escape_literal(schema),
        escape_literal(table),
    );

    if let Ok(row) = client.query_one(&estimate_sql as &str, &[]).await {
        let estimate: i64 = row.get(0);
        if estimate > 10_000 {
            return Ok(estimate);
        }
    }

    let sql = format!(
        "SELECT COUNT(*) FROM {}.{}",
        quote_ident(schema),
        quote_ident(table),
    );

    let row = client
        .query_one(&sql as &str, &[])
        .await
        .map_err(pg_err_str)?;

    let count: i64 = row.get(0);
    Ok(count)
}

pub(super) async fn update_cell(
    client: &Client,
    request: &UpdateCellRequest,
) -> Result<(), String> {
    if request.pk_columns.is_empty() {
        return Err("Cannot update: table has no primary key".to_string());
    }

    let set_clause = match &request.value {
        Some(v) => format!("{} = {}", quote_ident(&request.column), escape_literal(v)),
        None => format!("{} = NULL", quote_ident(&request.column)),
    };
    let where_clause = build_pk_where(DbKind::Postgres, &request.pk_columns, &request.pk_values)?;

    let sql = format!(
        "UPDATE {}.{} SET {} WHERE {}",
        quote_ident(&request.schema),
        quote_ident(&request.table),
        set_clause,
        where_clause,
    );

    let affected = client
        .execute(&sql as &str, &[])
        .await
        .map_err(pg_err_str)?;
    if affected == 0 {
        return Err("No rows matched — the row may have been modified or deleted".to_string());
    }
    Ok(())
}

pub(super) async fn insert_row(client: &Client, request: &InsertRowRequest) -> Result<(), String> {
    if request.columns.is_empty() {
        let sql = format!(
            "INSERT INTO {}.{} DEFAULT VALUES",
            quote_ident(&request.schema),
            quote_ident(&request.table),
        );
        client
            .execute(&sql as &str, &[])
            .await
            .map_err(pg_err_str)?;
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
        "INSERT INTO {}.{} ({}) VALUES ({})",
        quote_ident(&request.schema),
        quote_ident(&request.table),
        cols.join(", "),
        vals.join(", "),
    );

    client
        .execute(&sql as &str, &[])
        .await
        .map_err(pg_err_str)?;
    Ok(())
}

pub(super) async fn delete_row(client: &Client, request: &DeleteRowRequest) -> Result<u64, String> {
    if request.pk_columns.is_empty() {
        return Err("Cannot delete: table has no primary key".to_string());
    }

    let where_clause = build_pk_where(DbKind::Postgres, &request.pk_columns, &request.pk_values)?;
    let sql = format!(
        "DELETE FROM {}.{} WHERE {}",
        quote_ident(&request.schema),
        quote_ident(&request.table),
        where_clause,
    );

    let affected = client
        .execute(&sql as &str, &[])
        .await
        .map_err(pg_err_str)?;
    Ok(affected)
}

pub(super) async fn get_foreign_keys(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<Vec<ForeignKeyDetail>, String> {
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

pub(super) async fn apply_changes(
    client: &Client,
    request: &ApplyChangesRequest,
) -> Result<ApplyChangesResult, String> {
    let tbl = format!(
        "{}.{}",
        quote_ident(&request.schema),
        quote_ident(&request.table)
    );

    client.execute("BEGIN", &[]).await.map_err(pg_err_str)?;

    let rollback = |msg: String| async move {
        client.execute("ROLLBACK", &[]).await.ok();
        Err(msg)
    };

    // 1. Deletes
    let mut total_deleted: u64 = 0;
    for del in &request.deletes {
        let where_clause =
            match build_pk_where(DbKind::Postgres, &request.pk_columns, &del.pk_values) {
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
        let where_clause =
            match build_pk_where(DbKind::Postgres, &request.pk_columns, &edit.pk_values) {
                Ok(w) => w,
                Err(e) => return rollback(e).await,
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
                vals.join(", "),
            );
            match client.execute(&sql as &str, &[]).await {
                Ok(n) => total_inserted += n,
                Err(e) => return rollback(format!("Insert failed: {}", pg_err_str(e))).await,
            }
        }
    }

    client.execute("COMMIT", &[]).await.map_err(pg_err_str)?;

    Ok(ApplyChangesResult {
        deleted: total_deleted,
        updated: total_updated,
        inserted: total_inserted,
    })
}

pub(super) async fn get_completion_schema(
    client: &Client,
    schema: &str,
) -> Result<HashMap<String, Vec<String>>, String> {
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

pub(super) async fn get_schema_context(client: &Client) -> Result<String, String> {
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

pub(super) async fn table_listing(client: &Client, _active_schema: &str) -> Result<String, String> {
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
        listing.push_str(&format!(
            "{}.{}{} (~{} rows)\n",
            schema, table, kind_str, est
        ));
    }
    Ok(listing)
}

pub(super) async fn focused_schema_context(
    client: &Client,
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
            let marker = if s == schema && t == table {
                " ← CURRENT TABLE"
            } else {
                ""
            };
            context.push_str(&format!("TABLE {}{} (\n", full, marker));
            current_table = full;
        }

        let null_str = if nullable { "NULL" } else { "NOT NULL" };
        let pk_str = if is_pk { " PRIMARY KEY" } else { "" };
        let fk_str = fk_ref.map(|r| format!(" FK→{}", r)).unwrap_or_default();
        let def_str = default
            .map(|d| format!(" DEFAULT {}", d))
            .unwrap_or_default();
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

pub(super) async fn get_server_activity(client: &Client) -> Result<Vec<ServerActivity>, String> {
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

pub(super) async fn cancel_backend(client: &Client, pid: i32) -> Result<bool, String> {
    let row = client
        .query_one("SELECT pg_cancel_backend($1)", &[&pid])
        .await
        .map_err(pg_err_str)?;

    let result: bool = row.get(0);
    Ok(result)
}

pub(super) async fn terminate_backend(client: &Client, pid: i32) -> Result<bool, String> {
    let row = client
        .query_one("SELECT pg_terminate_backend($1)", &[&pid])
        .await
        .map_err(pg_err_str)?;

    let result: bool = row.get(0);
    Ok(result)
}

pub(super) async fn get_triggers(
    client: &Client,
    schema: &str,
) -> Result<Vec<TriggerInfo>, String> {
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

pub(super) async fn get_sequences(
    client: &Client,
    schema: &str,
) -> Result<Vec<SequenceInfo>, String> {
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

pub(super) async fn get_enums(client: &Client, schema: &str) -> Result<Vec<EnumInfo>, String> {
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

pub(super) async fn get_extensions(client: &Client) -> Result<Vec<ExtensionInfo>, String> {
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

pub(super) async fn get_roles(client: &Client) -> Result<Vec<RoleInfo>, String> {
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

pub(super) async fn explain(
    client: &Client,
    sql: &str,
    analyze: bool,
) -> Result<ExplainResult, String> {
    let explain_sql = if analyze {
        format!(
            "EXPLAIN (ANALYZE, COSTS, VERBOSE, BUFFERS, FORMAT JSON) {}",
            sql
        )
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
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("Failed to parse plan: {}", e))?;
        (text, v)
    };

    let plan_obj = parsed
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or("Empty plan array")?;

    let execution_time = plan_obj
        .get("Execution Time")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let planning_time = plan_obj
        .get("Planning Time")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let plan_node = plan_obj.get("Plan").unwrap_or(plan_obj);
    let total_cost = plan_node
        .get("Total Cost")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let node_type = plan_node
        .get("Node Type")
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

pub(super) async fn import_rows(
    client: &Client,
    request: &ImportRequest,
    columns: &[String],
    data_rows: &[Vec<String>],
) -> Result<ImportResult, String> {
    let mut imported: u64 = 0;
    let mut skipped: u64 = 0;
    let mut errors: Vec<String> = Vec::new();
    let col_list = columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");
    let table_ref = if request.schema.is_empty() || request.schema == "public" {
        quote_ident(&request.table)
    } else {
        format!(
            "{}.{}",
            quote_ident(&request.schema),
            quote_ident(&request.table)
        )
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
                    escape_literal(v)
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

    Ok(crate::types::ImportResult {
        rows_imported: imported,
        rows_skipped: skipped,
        errors,
    })
}

pub(super) async fn get_schema_foreign_keys(
    client: &Client,
    schema: &str,
) -> Result<HashMap<String, Vec<ForeignKeyDetail>>, String> {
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

pub(super) async fn execute_multi(client: &Client, sql: &str) -> Result<Vec<QueryResult>, String> {
    use tokio_postgres::SimpleQueryMessage;
    let start = Instant::now();
    let messages = client.simple_query(sql).await.map_err(pg_err_str)?;
    let elapsed = start.elapsed().as_millis();

    let mut results = Vec::new();
    let mut columns: Option<Vec<ColumnInfo>> = None;
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    for msg in messages {
        match msg {
            SimpleQueryMessage::RowDescription(cols) => {
                columns = Some(
                    cols.iter()
                        .map(|c| ColumnInfo {
                            name: c.name().to_string(),
                            type_name: "text".to_string(),
                        })
                        .collect(),
                );
            }
            SimpleQueryMessage::Row(row) => {
                rows.push(
                    (0..row.len())
                        .map(|i| row.get(i).map(str::to_string))
                        .collect(),
                );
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

pub(super) async fn run_sql_text(client: &Client, sql: &str) -> Result<String, String> {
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

pub(super) async fn list_schemas_text(client: &Client) -> Result<String, String> {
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
        out.push_str(&format!(
            "  {}{}\n",
            name,
            if is_system { " (system)" } else { "" }
        ));
    }
    Ok(out)
}

pub(super) async fn list_tables_text(client: &Client, schema: &str) -> Result<String, String> {
    let sql = format!(
        "SELECT c.relname AS name, \
         CASE c.relkind WHEN 'r' THEN 'table' WHEN 'v' THEN 'view' WHEN 'm' THEN 'materialized view' ELSE c.relkind::text END AS type, \
         c.reltuples::bigint AS estimated_rows \
         FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = {} AND c.relkind IN ('r','v','m') \
         ORDER BY c.relname",
        escape_literal(schema)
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

pub(super) async fn describe_table_text(
    client: &Client,
    schema: &str,
    table: &str,
) -> Result<String, String> {
    let col_sql = format!(
        "SELECT c.column_name, c.data_type, c.is_nullable, c.column_default, \
         CASE WHEN pk.column_name IS NOT NULL THEN true ELSE false END AS is_pk \
         FROM information_schema.columns c \
         LEFT JOIN ( \
           SELECT kcu.column_name FROM information_schema.table_constraints tc \
           JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema \
           WHERE tc.constraint_type = 'PRIMARY KEY' AND tc.table_schema = {schema} AND tc.table_name = {table} \
         ) pk ON pk.column_name = c.column_name \
         WHERE c.table_schema = {schema} AND c.table_name = {table} \
         ORDER BY c.ordinal_position",
        schema = escape_literal(schema),
        table = escape_literal(table)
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
            if nullable == "YES" {
                "NULL"
            } else {
                "NOT NULL"
            },
            if is_pk { " PK" } else { "" },
            default
                .map(|d| format!(" DEFAULT {}", d))
                .unwrap_or_default()
        ));
    }

    let idx_sql = format!(
        "SELECT indexname, indexdef FROM pg_indexes WHERE schemaname = {} AND tablename = {}",
        escape_literal(schema),
        escape_literal(table)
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
         WHERE conrelid = {}::regclass AND contype = 'f'",
        escape_literal(&format!("{}.{}", schema, table))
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

pub(super) async fn readonly_query_text(client: &Client, sql: &str) -> Result<String, String> {
    client
        .execute("BEGIN READ ONLY", &[])
        .await
        .map_err(pg_err_str)?;
    client
        .execute("SET LOCAL statement_timeout = '5s'", &[])
        .await
        .ok();
    let result = client.query(sql, &[]).await;
    client.execute("ROLLBACK", &[]).await.ok();
    match result {
        Ok(rows) => format_query_rows(&rows, 50),
        Err(e) => Ok(format!("Query error: {}", e)),
    }
}

pub(super) async fn explain_text(client: &Client, sql: &str) -> Result<String, String> {
    client
        .execute("BEGIN READ ONLY", &[])
        .await
        .map_err(pg_err_str)?;
    client
        .execute("SET LOCAL statement_timeout = '10s'", &[])
        .await
        .ok();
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

pub(super) async fn table_overview(client: &Client) -> Result<String, String> {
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
        listing.push_str(&format!(
            "  {}.{} ({}, ~{} rows)\n",
            schema, table, kind, est
        ));
    }
    Ok(if listing.is_empty() {
        "(no tables found)".to_string()
    } else {
        listing
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn error_position_is_human_readable() {
        use tokio_postgres::error::ErrorPosition;
        assert_eq!(
            super::format_error_position(&ErrorPosition::Original(15)),
            "character 15"
        );
        assert_eq!(
            super::format_error_position(&ErrorPosition::Internal {
                position: 3,
                query: "SELECT x".into()
            }),
            "character 3 of internal query: SELECT x"
        );
    }
}
