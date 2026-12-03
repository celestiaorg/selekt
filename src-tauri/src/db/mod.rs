mod postgres;
pub mod sql;
mod sqlite;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_postgres::{AsyncMessage, Client, Connection};

use crate::types::*;

pub(crate) use postgres::pg_err_str;
use sql::escape_conn_value;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum DbKind {
    #[default]
    Postgres,
    Sqlite,
}

impl DbKind {
    pub fn label(self) -> &'static str {
        match self {
            DbKind::Postgres => "PostgreSQL",
            DbKind::Sqlite => "SQLite",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            DbKind::Postgres => "postgres",
            DbKind::Sqlite => "sqlite",
        }
    }
}

impl rusqlite::types::ToSql for DbKind {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(self.as_str().into())
    }
}

impl rusqlite::types::FromSql for DbKind {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        Ok(match value.as_str() {
            Ok("sqlite") => DbKind::Sqlite,
            _ => DbKind::Postgres,
        })
    }
}

type SqliteConn = Arc<std::sync::Mutex<rusqlite::Connection>>;

/// Column names and stringified cell values.
pub type Grid = (Vec<String>, Vec<Vec<Option<String>>>);

#[derive(Clone)]
pub enum DbConn {
    Postgres(Arc<Client>),
    Sqlite(SqliteConn),
}

async fn blocking<T, F>(conn: &SqliteConn, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&SqliteConn) -> Result<T, String> + Send + 'static,
{
    let c = conn.clone();
    tokio::task::spawn_blocking(move || f(&c))
        .await
        .map_err(|e| e.to_string())?
}

pub async fn test_connection(config: &ConnectionConfig) -> Result<String, String> {
    match config.db_type {
        DbKind::Sqlite => {
            let path = config
                .file_path
                .clone()
                .ok_or("SQLite requires a file path")?;
            tokio::task::spawn_blocking(move || sqlite::test_connection(&path))
                .await
                .map_err(|e| e.to_string())?
        }
        DbKind::Postgres => postgres::test_connection(config).await,
    }
}

impl DbConn {
    pub fn kind(&self) -> DbKind {
        match self {
            DbConn::Postgres(_) => DbKind::Postgres,
            DbConn::Sqlite(_) => DbKind::Sqlite,
        }
    }

    pub async fn get_databases(&self) -> Result<Vec<String>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_databases(c).await,
            DbConn::Sqlite(c) => sqlite::get_databases(c),
        }
    }

    pub async fn get_schemas(&self) -> Result<Vec<SchemaInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_schemas(c).await,
            DbConn::Sqlite(c) => sqlite::get_schemas(c),
        }
    }

    pub async fn get_tables(&self, schema: &str) -> Result<Vec<TableInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_tables(c, schema).await,
            DbConn::Sqlite(c) => {
                let s = schema.to_owned();
                blocking(c, move |c| sqlite::get_tables(c, &s)).await
            }
        }
    }

    pub async fn get_columns(
        &self,
        schema: &str,
        table: &str,
    ) -> Result<Vec<ColumnDetail>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_columns(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_columns(c, &s, &t)).await
            }
        }
    }

    pub async fn get_indexes(&self, schema: &str, table: &str) -> Result<Vec<IndexInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_indexes(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_indexes(c, &s, &t)).await
            }
        }
    }

    pub async fn get_constraints(
        &self,
        schema: &str,
        table: &str,
    ) -> Result<Vec<ConstraintInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_constraints(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_constraints(c, &s, &t)).await
            }
        }
    }

    pub async fn get_functions(&self, schema: &str) -> Result<Vec<FunctionInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_functions(c, schema).await,
            DbConn::Sqlite(c) => sqlite::get_functions(c, schema),
        }
    }

    pub async fn get_foreign_keys(
        &self,
        schema: &str,
        table: &str,
    ) -> Result<Vec<ForeignKeyDetail>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_foreign_keys(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_foreign_keys(c, &s, &t)).await
            }
        }
    }

    pub async fn get_schema_foreign_keys(
        &self,
        schema: &str,
    ) -> Result<HashMap<String, Vec<ForeignKeyDetail>>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_schema_foreign_keys(c, schema).await,
            DbConn::Sqlite(c) => {
                let s = schema.to_owned();
                blocking(c, move |c| sqlite::get_schema_foreign_keys(c, &s)).await
            }
        }
    }

    pub async fn get_completion_schema(
        &self,
        schema: &str,
    ) -> Result<HashMap<String, Vec<String>>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_completion_schema(c, schema).await,
            DbConn::Sqlite(c) => {
                let s = schema.to_owned();
                blocking(c, move |c| sqlite::get_completion_schema(c, &s)).await
            }
        }
    }

    pub async fn get_schema_context(&self) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_schema_context(c).await,
            DbConn::Sqlite(c) => blocking(c, sqlite::get_schema_context).await,
        }
    }

    pub async fn get_triggers(&self, schema: &str) -> Result<Vec<TriggerInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_triggers(c, schema).await,
            DbConn::Sqlite(c) => blocking(c, sqlite::get_triggers).await,
        }
    }

    pub async fn get_sequences(&self, schema: &str) -> Result<Vec<SequenceInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_sequences(c, schema).await,
            DbConn::Sqlite(_) => Ok(vec![]),
        }
    }

    pub async fn get_enums(&self, schema: &str) -> Result<Vec<EnumInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_enums(c, schema).await,
            DbConn::Sqlite(_) => Ok(vec![]),
        }
    }

    pub async fn get_extensions(&self) -> Result<Vec<ExtensionInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_extensions(c).await,
            DbConn::Sqlite(_) => Ok(vec![]),
        }
    }

    pub async fn get_roles(&self) -> Result<Vec<RoleInfo>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_roles(c).await,
            DbConn::Sqlite(_) => Ok(vec![]),
        }
    }

    pub async fn execute_query(&self, sql: &str) -> Result<QueryResult, String> {
        match self {
            DbConn::Postgres(c) => postgres::execute_query(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| sqlite::execute_query(c, &sql)).await
            }
        }
    }

    pub async fn execute_multi(&self, sql: &str) -> Result<Vec<QueryResult>, String> {
        match self {
            DbConn::Postgres(c) => postgres::execute_multi(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| sqlite::execute_multi(c, &sql)).await
            }
        }
    }

    pub async fn explain(&self, sql: &str, analyze: bool) -> Result<ExplainResult, String> {
        match self {
            DbConn::Postgres(c) => postgres::explain(c, sql, analyze).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| sqlite::explain(c, &sql)).await
            }
        }
    }

    pub async fn get_table_data(&self, request: &TableDataRequest) -> Result<QueryResult, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_table_data(c, request).await,
            DbConn::Sqlite(c) => {
                let r = request.clone();
                blocking(c, move |c| sqlite::get_table_data(c, &r)).await
            }
        }
    }

    pub async fn get_row_count(&self, schema: &str, table: &str) -> Result<i64, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_row_count(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_row_count(c, &s, &t)).await
            }
        }
    }

    pub async fn update_cell(&self, request: &UpdateCellRequest) -> Result<(), String> {
        match self {
            DbConn::Postgres(c) => postgres::update_cell(c, request).await,
            DbConn::Sqlite(c) => {
                let r = request.clone();
                blocking(c, move |c| sqlite::update_cell(c, &r)).await
            }
        }
    }

    pub async fn insert_row(&self, request: &InsertRowRequest) -> Result<(), String> {
        match self {
            DbConn::Postgres(c) => postgres::insert_row(c, request).await,
            DbConn::Sqlite(c) => {
                let r = request.clone();
                blocking(c, move |c| sqlite::insert_row(c, &r)).await
            }
        }
    }

    pub async fn delete_row(&self, request: &DeleteRowRequest) -> Result<u64, String> {
        match self {
            DbConn::Postgres(c) => postgres::delete_row(c, request).await,
            DbConn::Sqlite(c) => {
                let r = request.clone();
                blocking(c, move |c| sqlite::delete_row(c, &r)).await
            }
        }
    }

    pub async fn apply_changes(
        &self,
        request: &ApplyChangesRequest,
    ) -> Result<ApplyChangesResult, String> {
        match self {
            DbConn::Postgres(c) => postgres::apply_changes(c, request).await,
            DbConn::Sqlite(c) => {
                let r = request.clone();
                blocking(c, move |c| sqlite::apply_changes(c, &r)).await
            }
        }
    }

    /// Postgres returns empty vectors for an empty result; SQLite errors instead.
    pub async fn export_rows(&self, sql: &str) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
        match self {
            DbConn::Postgres(c) => postgres::export_rows(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| sqlite::export_rows(c, &sql)).await
            }
        }
    }

    pub async fn import_rows(
        &self,
        request: &ImportRequest,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    ) -> Result<ImportResult, String> {
        match self {
            DbConn::Postgres(c) => postgres::import_rows(c, request, &columns, &rows).await,
            DbConn::Sqlite(c) => {
                let table = request.table.clone();
                blocking(c, move |c| sqlite::import_rows(c, &table, &columns, &rows)).await
            }
        }
    }

    pub async fn get_server_activity(&self) -> Result<Vec<ServerActivity>, String> {
        match self {
            DbConn::Postgres(c) => postgres::get_server_activity(c).await,
            DbConn::Sqlite(_) => Ok(vec![]),
        }
    }

    pub async fn cancel_backend(&self, pid: i32) -> Result<bool, String> {
        match self {
            DbConn::Postgres(c) => postgres::cancel_backend(c, pid).await,
            DbConn::Sqlite(_) => {
                Err("cancel_backend is only supported for PostgreSQL connections".to_string())
            }
        }
    }

    pub async fn terminate_backend(&self, pid: i32) -> Result<bool, String> {
        match self {
            DbConn::Postgres(c) => postgres::terminate_backend(c, pid).await,
            DbConn::Sqlite(_) => {
                Err("terminate_backend is only supported for PostgreSQL connections".to_string())
            }
        }
    }
}

/// Plain-text renderings of database objects and query results for AI prompts and tools.
impl DbConn {
    pub async fn table_listing(&self, schema: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::table_listing(c, schema).await,
            DbConn::Sqlite(c) => {
                let s = schema.to_owned();
                blocking(c, move |c| sqlite::get_table_listing(c, &s)).await
            }
        }
    }

    pub async fn table_overview(&self) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::table_overview(c).await,
            DbConn::Sqlite(c) => blocking(c, sqlite::table_overview).await,
        }
    }

    pub async fn focused_schema_context(
        &self,
        schema: &str,
        table: &str,
    ) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::focused_schema_context(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let (s, t) = (schema.to_owned(), table.to_owned());
                blocking(c, move |c| sqlite::get_focused_schema_context(c, &s, &t)).await
            }
        }
    }

    pub async fn run_sql_text(&self, sql: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::run_sql_text(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| Ok(sqlite::run_sql_text(c, &sql))).await
            }
        }
    }

    pub async fn list_schemas_text(&self) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::list_schemas_text(c).await,
            DbConn::Sqlite(_) => Ok("Schemas:\n  main\n".to_string()),
        }
    }

    pub async fn list_tables_text(&self, schema: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::list_tables_text(c, schema).await,
            DbConn::Sqlite(c) => blocking(c, sqlite::list_tables_text).await,
        }
    }

    pub async fn describe_table_text(&self, schema: &str, table: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::describe_table_text(c, schema, table).await,
            DbConn::Sqlite(c) => {
                let t = table.to_owned();
                blocking(c, move |c| {
                    sqlite::get_focused_schema_context(c, "main", &t)
                })
                .await
            }
        }
    }

    pub async fn readonly_query_text(&self, sql: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::readonly_query_text(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| Ok(sqlite::readonly_query_text(c, &sql))).await
            }
        }
    }

    pub async fn explain_text(&self, sql: &str) -> Result<String, String> {
        match self {
            DbConn::Postgres(c) => postgres::explain_text(c, sql).await,
            DbConn::Sqlite(c) => {
                let sql = sql.to_owned();
                blocking(c, move |c| Ok(sqlite::explain_text(c, &sql))).await
            }
        }
    }
}

pub struct DbManager {
    conns: HashMap<String, DbConn>,
    tasks: HashMap<String, JoinHandle<()>>,
    configs: HashMap<String, ConnectionConfig>,
    pub listeners: HashMap<String, (Arc<Client>, JoinHandle<()>)>,
    /// Separate session per connection for report queries, so their read-only transactions
    /// never share a session with editor statements.
    report_clients: HashMap<String, (Arc<Mutex<Client>>, JoinHandle<()>)>,
    /// In-flight reconnects by connection id, each with a unique attempt number so an attempt
    /// superseded by `connect`/`disconnect` (or a later attempt) never installs its session.
    reconnecting: HashMap<String, u64>,
    reconnect_attempts: u64,
    /// Connections reconnected after a drop whose editor has not yet been told.
    session_reset: HashSet<String>,
}

impl DbManager {
    pub fn new() -> Self {
        Self {
            conns: HashMap::new(),
            tasks: HashMap::new(),
            configs: HashMap::new(),
            listeners: HashMap::new(),
            report_clients: HashMap::new(),
            reconnecting: HashMap::new(),
            reconnect_attempts: 0,
            session_reset: HashSet::new(),
        }
    }

    pub async fn connect(&mut self, config: &ConnectionConfig) -> Result<(), String> {
        let (client, task_handle) = match config.db_type {
            DbKind::Sqlite => {
                self.disconnect(&config.id);
                return self.connect_sqlite(config);
            }
            DbKind::Postgres => pg_connect(config, |_| {}).await?,
        };
        self.disconnect(&config.id);
        self.conns
            .insert(config.id.clone(), DbConn::Postgres(Arc::new(client)));
        self.tasks.insert(config.id.clone(), task_handle);
        self.configs.insert(config.id.clone(), config.clone());

        log::info!("Connected to {} ({})", config.name, config.id);
        Ok(())
    }

    fn connect_sqlite(&mut self, config: &ConnectionConfig) -> Result<(), String> {
        let path = config
            .file_path
            .as_deref()
            .ok_or_else(|| "SQLite connection requires a file path".to_string())?;

        let conn = rusqlite::Connection::open(path)
            .map_err(|e| format!("SQLite connection failed: {}", e))?;

        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
            .map_err(|e| format!("SQLite PRAGMA failed: {}", e))?;

        self.conns.insert(
            config.id.clone(),
            DbConn::Sqlite(Arc::new(std::sync::Mutex::new(conn))),
        );

        log::info!("Connected to SQLite {} ({})", config.name, config.id);
        Ok(())
    }

    pub fn get_config(&self, id: &str) -> Result<ConnectionConfig, String> {
        self.configs
            .get(id)
            .cloned()
            .ok_or_else(|| format!("No active Postgres connection: {}", id))
    }

    pub fn disconnect(&mut self, id: &str) {
        self.conns.remove(id);
        self.configs.remove(id);
        if let Some(handle) = self.tasks.remove(id) {
            handle.abort();
        }
        if let Some((_, handle)) = self.report_clients.remove(id) {
            handle.abort();
        }
        self.reconnecting.remove(id);
        self.session_reset.remove(id);
        log::info!("Disconnected: {}", id);
    }
}

/// The connection's session. When the server has dropped a Postgres session, this makes one
/// reconnect attempt (outside the manager lock) and flags the connection so `get_session`
/// reports the lost transaction. Calls during the attempt are told to retry; after a failed
/// attempt they error without connecting again, so a failing login is never repeated.
pub async fn get_conn(db: &SharedDbManager, id: &str) -> Result<DbConn, String> {
    let (config, attempt) = {
        let mut m = db.lock().await;
        match m.conns.get(id) {
            Some(DbConn::Postgres(c)) if c.is_closed() => {}
            Some(c) => return Ok(c.clone()),
            None if m.reconnecting.contains_key(id) => {
                return Err("Reconnecting to the server; try again in a moment.".into())
            }
            None if m.configs.contains_key(id) => {
                return Err("The connection to the server was lost. Reconnect to continue.".into())
            }
            None => return Err(format!("No active connection: {}", id)),
        }
        log::warn!("Connection {} dropped; reconnecting once", id);
        m.conns.remove(id);
        if let Some(handle) = m.tasks.remove(id) {
            handle.abort();
        }
        m.reconnect_attempts += 1;
        let attempt = m.reconnect_attempts;
        m.reconnecting.insert(id.to_string(), attempt);
        (m.get_config(id)?, attempt)
    };
    // Spawned so the `reconnecting` entry is always resolved, even if the caller is dropped.
    let (db, id) = (db.clone(), id.to_string());
    tokio::spawn(async move {
        let connected = pg_connect(&config, |_| {}).await;
        let mut m = db.lock().await;
        if m.reconnecting.get(&id) != Some(&attempt) {
            if let Ok((_, handle)) = connected {
                handle.abort();
            }
            return Err("The connection changed while reconnecting; run again.".into());
        }
        m.reconnecting.remove(&id);
        let (client, handle) = connected.map_err(|e| {
            format!(
                "The server closed the connection and reconnecting failed: {e}. Reconnect to continue."
            )
        })?;
        let conn = DbConn::Postgres(Arc::new(client));
        m.conns.insert(id.clone(), conn.clone());
        m.tasks.insert(id.clone(), handle);
        m.session_reset.insert(id);
        Ok(conn)
    })
    .await
    .map_err(|e| format!("Reconnect task failed: {e}"))?
}

/// The session for running the user's SQL. Fails once after a reconnect so the user learns
/// that their open transaction and session state are gone before running more statements.
pub async fn get_session(db: &SharedDbManager, id: &str) -> Result<DbConn, String> {
    let conn = get_conn(db, id).await?;
    if db.lock().await.session_reset.remove(id) {
        return Err(
            "The server closed the connection, so any open transaction was rolled back and \
             session settings (SET, temp tables, locks) were lost. Reconnected; run again to \
             continue."
                .into(),
        );
    }
    Ok(conn)
}

/// The connection's report session, opened on first use and reopened if it has dropped.
async fn report_client(
    db: &SharedDbManager,
    connection_id: &str,
) -> Result<Arc<Mutex<Client>>, String> {
    // A locked client is mid-query, so it is alive.
    let alive = |c: &Mutex<Client>| c.try_lock().map_or(true, |c| !c.is_closed());
    let config = {
        let manager = db.lock().await;
        match manager.report_clients.get(connection_id) {
            Some((c, _)) if alive(c) => return Ok(c.clone()),
            _ => manager.get_config(connection_id)?,
        }
    };
    let (client, handle) = pg_connect(&config, |_| {}).await?;
    let mut manager = db.lock().await;
    if let Some((c, _)) = manager
        .report_clients
        .get(connection_id)
        .filter(|(c, _)| alive(c))
    {
        handle.abort();
        return Ok(c.clone());
    }
    let client = Arc::new(Mutex::new(client));
    if let Some((_, old)) = manager
        .report_clients
        .insert(connection_id.to_string(), (client.clone(), handle))
    {
        old.abort();
    }
    Ok(client)
}

/// Run a read-only query and fetch at most `max_rows` rows. Postgres uses a dedicated session
/// so editor statements are unaffected; SQLite rejects statements that are not read-only queries.
pub async fn query_readonly(
    db: &SharedDbManager,
    connection_id: &str,
    sql: &str,
    max_rows: usize,
) -> Result<Grid, String> {
    match get_conn(db, connection_id).await? {
        DbConn::Sqlite(c) => {
            let sql = sql.to_owned();
            blocking(&c, move |c| sqlite::query_readonly(c, &sql, max_rows)).await
        }
        DbConn::Postgres(_) => {
            postgres::query_readonly(report_client(db, connection_id).await?, sql, max_rows).await
        }
    }
}

/// Opens a Postgres connection using the app's SSL rules. `on_message` receives
/// server notices and LISTEN/NOTIFY notifications while the connection is driven.
pub async fn pg_connect<F>(
    config: &ConnectionConfig,
    on_message: F,
) -> Result<(Client, JoinHandle<()>), String>
where
    F: FnMut(AsyncMessage) + Send + 'static,
{
    let conn_str = format!(
        "host={} port={} dbname={} user={} password={} connect_timeout=10 keepalives_idle=30 application_name=Selekt",
        escape_conn_value(&config.host),
        config.port,
        escape_conn_value(&config.database),
        escape_conn_value(&config.user),
        escape_conn_value(&config.password),
    );

    if config.ssl_mode == "disable" {
        let (c, conn) = tokio_postgres::connect(&conn_str, tokio_postgres::NoTls)
            .await
            .map_err(|e| format!("Connection failed: {}", e))?;
        return Ok((c, drive(conn, on_message)));
    }

    let mut builder = native_tls::TlsConnector::builder();
    if config.ssl_mode != "verify-full" {
        builder.danger_accept_invalid_certs(true);
        builder.danger_accept_invalid_hostnames(true);
    }
    let tls = builder.build().map_err(|e| format!("TLS error: {}", e))?;
    let connector = postgres_native_tls::MakeTlsConnector::new(tls);

    let ssl_conn_str = format!("{} sslmode={}", conn_str, config.ssl_mode);
    let (c, conn) = tokio_postgres::connect(&ssl_conn_str, connector)
        .await
        .map_err(|e| format!("Connection failed: {}", e))?;
    Ok((c, drive(conn, on_message)))
}

fn drive<S, T, F>(mut conn: Connection<S, T>, mut on_message: F) -> JoinHandle<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    T: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: FnMut(AsyncMessage) + Send + 'static,
{
    tokio::spawn(async move {
        loop {
            match std::future::poll_fn(|cx| conn.poll_message(cx)).await {
                Some(Ok(msg)) => on_message(msg),
                Some(Err(e)) => {
                    log::error!("Postgres connection error: {}", e);
                    break;
                }
                None => break,
            }
        }
    })
}

pub type SharedDbManager = Arc<Mutex<DbManager>>;

pub fn create_db_manager() -> SharedDbManager {
    Arc::new(Mutex::new(DbManager::new()))
}

#[cfg(test)]
mod tests {
    use super::DbKind;

    #[test]
    fn db_kind_wire_and_storage_format() {
        assert_eq!(
            serde_json::to_string(&DbKind::Sqlite).unwrap(),
            "\"sqlite\""
        );
        assert_eq!(
            serde_json::from_str::<DbKind>("\"postgres\"").unwrap(),
            DbKind::Postgres
        );
        let cfg: crate::types::ConnectionConfig = serde_json::from_str(
            r#"{"id":"a","name":"n","host":"h","port":5432,"database":"d","user":"u","password":"","ssl_mode":"disable","color":null,"file_path":null}"#,
        ).unwrap();
        assert_eq!(cfg.db_type, DbKind::Postgres);

        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for (stored, want) in [
            ("sqlite", DbKind::Sqlite),
            ("postgres", DbKind::Postgres),
            ("", DbKind::Postgres),
            ("mysql", DbKind::Postgres),
        ] {
            let got: DbKind = conn.query_row("SELECT ?1", [stored], |r| r.get(0)).unwrap();
            assert_eq!(got, want, "{stored:?}");
        }
        let back: String = conn
            .query_row("SELECT ?1", [DbKind::Sqlite], |r| r.get(0))
            .unwrap();
        assert_eq!(back, "sqlite");
    }

    /// Needs a local Postgres: `cargo test -- --ignored reconnects`.
    #[tokio::test]
    #[ignore]
    async fn reconnects_after_server_drops_session() {
        let config: crate::types::ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "t", "name": "t", "host": "localhost", "port": 5432, "database": "postgres",
            "user": std::env::var("USER").unwrap(), "password": "", "ssl_mode": "disable",
            "color": null, "file_path": null,
        }))
        .unwrap();
        let db = std::sync::Arc::new(super::Mutex::new(super::DbManager::new()));
        db.lock().await.connect(&config).await.unwrap();
        let conn = super::get_conn(&db, "t").await.unwrap();
        conn.execute_multi("SELECT pg_terminate_backend(pg_backend_pid())")
            .await
            .ok();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(conn.execute_query("SELECT 1").await.is_err());
        super::get_conn(&db, "t").await.unwrap();
        let reset = super::get_session(&db, "t").await.err().unwrap();
        assert!(reset.contains("transaction was rolled back"), "{reset}");
        let r = super::get_session(&db, "t")
            .await
            .unwrap()
            .execute_query("SELECT 1")
            .await;
        assert_eq!(r.unwrap().rows, vec![vec![Some("1".to_string())]]);
    }

    #[tokio::test]
    async fn session_reset_is_reported_once_to_user_sql() {
        let db = std::sync::Arc::new(super::Mutex::new(super::DbManager::new()));
        {
            let mut m = db.lock().await;
            m.conns.insert(
                "t".into(),
                super::DbConn::Sqlite(std::sync::Arc::new(std::sync::Mutex::new(
                    rusqlite::Connection::open_in_memory().unwrap(),
                ))),
            );
            m.session_reset.insert("t".into());
        }
        assert!(super::get_conn(&db, "t").await.is_ok());
        let err = super::get_session(&db, "t").await.err().unwrap();
        assert!(err.contains("transaction was rolled back"), "{err}");
        assert!(super::get_session(&db, "t").await.is_ok());
    }

    #[tokio::test]
    async fn lost_connection_errors_without_connecting() {
        let config: crate::types::ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "t", "name": "t", "host": "127.0.0.1", "port": 1, "database": "postgres",
            "user": "u", "password": "", "ssl_mode": "disable",
            "color": null, "file_path": null,
        }))
        .unwrap();
        let db = std::sync::Arc::new(super::Mutex::new(super::DbManager::new()));
        db.lock().await.configs.insert("t".into(), config);
        let err = super::get_conn(&db, "t").await.err().unwrap();
        assert_eq!(
            err,
            "The connection to the server was lost. Reconnect to continue."
        );
    }
}
