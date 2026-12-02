pub mod ai;
pub mod connection;
pub mod ops;
pub mod query;
pub mod schema;
pub mod storage;

use crate::db::{DbConn, SharedDbManager};

async fn conn(db: &SharedDbManager, connection_id: &str) -> Result<DbConn, String> {
    db.lock().await.get_conn(connection_id)
}
