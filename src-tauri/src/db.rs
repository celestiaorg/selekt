use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_postgres::{AsyncMessage, Client, Connection};

use crate::types::ConnectionConfig;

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

#[derive(Clone)]
pub enum DbConn {
    Postgres(Arc<Client>),
    Sqlite(Arc<std::sync::Mutex<rusqlite::Connection>>),
}

pub struct DbManager {
    conns: HashMap<String, DbConn>,
    tasks: HashMap<String, JoinHandle<()>>,
    configs: HashMap<String, ConnectionConfig>,
    pub listeners: HashMap<String, (Arc<Client>, JoinHandle<()>)>,
    /// Separate session per connection for report queries, so their read-only transactions
    /// never share a session with editor statements.
    pub report_clients: HashMap<String, (Arc<Mutex<Client>>, JoinHandle<()>)>,
}

impl DbManager {
    pub fn new() -> Self {
        Self {
            conns: HashMap::new(),
            tasks: HashMap::new(),
            configs: HashMap::new(),
            listeners: HashMap::new(),
            report_clients: HashMap::new(),
        }
    }

    pub async fn connect(&mut self, config: &ConnectionConfig) -> Result<(), String> {
        if self.conns.contains_key(&config.id) {
            self.disconnect(&config.id);
        }

        if config.db_type == "sqlite" {
            return self.connect_sqlite(config);
        }

        let (client, task_handle) = pg_connect(config, |_| {}).await?;

        self.conns.insert(config.id.clone(), DbConn::Postgres(Arc::new(client)));
        self.tasks.insert(config.id.clone(), task_handle);
        self.configs.insert(config.id.clone(), config.clone());

        log::info!("Connected to {} ({})", config.name, config.id);
        Ok(())
    }

    fn connect_sqlite(&mut self, config: &ConnectionConfig) -> Result<(), String> {
        let path = config.file_path.as_deref()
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

    pub fn get_conn(&self, id: &str) -> Result<DbConn, String> {
        self.conns
            .get(id)
            .cloned()
            .ok_or_else(|| format!("No active connection: {}", id))
    }

    pub fn get_client(&self, id: &str) -> Result<Arc<Client>, String> {
        match self.conns.get(id) {
            Some(DbConn::Postgres(c)) => Ok(c.clone()),
            Some(DbConn::Sqlite(_)) => Err("Expected Postgres connection, got SQLite".to_string()),
            None => Err(format!("No active connection: {}", id)),
        }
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
        log::info!("Disconnected: {}", id);
    }
}

/// Opens a Postgres connection using the app's SSL rules. `on_message` receives
/// server notices and LISTEN/NOTIFY notifications while the connection is driven.
pub async fn pg_connect<F>(config: &ConnectionConfig, on_message: F) -> Result<(Client, JoinHandle<()>), String>
where
    F: FnMut(AsyncMessage) + Send + 'static,
{
    let conn_str = format!(
        "host={} port={} dbname={} user={} password={} connect_timeout=10",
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
