use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tokio_postgres::Client;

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

pub struct DbManager {
    clients: HashMap<String, Arc<Client>>,
    tasks: HashMap<String, JoinHandle<()>>,
}

impl DbManager {
    pub fn new() -> Self {
        Self {
            clients: HashMap::new(),
            tasks: HashMap::new(),
        }
    }

    pub async fn connect(&mut self, config: &ConnectionConfig) -> Result<(), String> {
        if self.clients.contains_key(&config.id) {
            self.disconnect(&config.id);
        }

        let conn_str = format!(
            "host={} port={} dbname={} user={} password={} connect_timeout=10",
            escape_conn_value(&config.host),
            config.port,
            escape_conn_value(&config.database),
            escape_conn_value(&config.user),
            escape_conn_value(&config.password),
        );

        let (client, task_handle) = if config.ssl_mode == "disable" {
            let (c, conn) = tokio_postgres::connect(&conn_str, tokio_postgres::NoTls)
                .await
                .map_err(|e| format!("Connection failed: {}", e))?;
            let h = tokio::spawn(async move {
                if let Err(e) = conn.await {
                    log::error!("Postgres connection error: {}", e);
                }
            });
            (c, h)
        } else {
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
            let h = tokio::spawn(async move {
                if let Err(e) = conn.await {
                    log::error!("Postgres connection error: {}", e);
                }
            });
            (c, h)
        };

        self.clients.insert(config.id.clone(), Arc::new(client));
        self.tasks.insert(config.id.clone(), task_handle);

        log::info!("Connected to {} ({})", config.name, config.id);
        Ok(())
    }

    pub fn get_client(&self, id: &str) -> Result<Arc<Client>, String> {
        self.clients
            .get(id)
            .cloned()
            .ok_or_else(|| format!("No active connection: {}", id))
    }

    pub fn disconnect(&mut self, id: &str) {
        self.clients.remove(id);
        if let Some(handle) = self.tasks.remove(id) {
            handle.abort();
        }
        log::info!("Disconnected: {}", id);
    }

    pub fn is_connected(&self, id: &str) -> bool {
        self.clients.contains_key(id)
    }
}

pub type SharedDbManager = Arc<Mutex<DbManager>>;

pub fn create_db_manager() -> SharedDbManager {
    Arc::new(Mutex::new(DbManager::new()))
}
