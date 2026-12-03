pub mod ai;
pub mod connection;
pub mod ops;
pub mod query;
pub mod schema;
pub mod storage;

use crate::db::{get_conn, DbConn, SharedDbManager};

async fn conn(db: &SharedDbManager, connection_id: &str) -> Result<DbConn, String> {
    get_conn(db, connection_id).await
}
