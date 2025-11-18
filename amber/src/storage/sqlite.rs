use crate::Diffable;

use super::{Blob, BlobStorage};
use bincode::{Decode, Encode};
use hash::Hash;
pub use r2d2_sqlite::SqliteConnectionManager;

pub struct SqliteStorage {
    pool: r2d2::Pool<SqliteConnectionManager>,
}

impl SqliteStorage {
    pub fn new(
        pool: r2d2::Pool<SqliteConnectionManager>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // Initialize the schema
        let conn = pool.get()?;

        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS blob (
                hash BLOB PRIMARY KEY NOT NULL,
                created_at INTEGER NOT NULL DEFAULT (unixepoch()),
                data BLOB NOT NULL
            )",
            [],
        )?;
        conn.execute("CREATE INDEX IF NOT EXISTS idx_blob_hash ON blob(hash)", [])?;

        Ok(Self { pool })
    }

    pub fn memory() -> Result<Self, Box<dyn std::error::Error>> {
        Self::new(r2d2::Pool::new(SqliteConnectionManager::memory())?)
    }

    pub fn file(path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new(r2d2::Pool::new(SqliteConnectionManager::file(path))?)
    }
}

impl BlobStorage for SqliteStorage {
    async fn write<T>(
        &self,
        blob: Blob<T>,
    ) -> Result<Hash<T>, Box<dyn std::error::Error + Send + Sync>>
    where
        T: Encode + Decode<()> + Send + Sync + 'static,
    {
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let hash = blob.hash();
            let hash_bytes = hash.as_bytes();
            let bytes = blob.bytes();

            let conn = pool.get().expect("failed to get connection");
            conn.execute(
                "INSERT OR IGNORE INTO blob (hash, data) VALUES (?1, ?2)",
                rusqlite::params![hash_bytes, bytes],
            )
            .expect("failed to write blob");

            hash.clone()
        })
        .await
        .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
    }

    // add a warning to make it fast later
    #[warn(unoptimized)]
    async fn read_many<T>(
        &self,
        hashes: Vec<Hash<T>>,
    ) -> Vec<Result<Blob<T>, Box<dyn std::error::Error + Send + Sync>>>
    where
        T: Diffable + Send + Sync,
    {
        let futures = hashes
            .iter()
            .map(|hash| {
                let pool = self.pool.clone();
                let hash_bytes = hash.as_bytes().to_vec();

                async move {
                    tokio::task::spawn_blocking(move || {
                        let conn = pool.get().expect("failed to get connection");
                        let bytes = conn
                            .query_row(
                                "SELECT data FROM blob WHERE hash = ?1",
                                rusqlite::params![hash_bytes],
                                |row| row.get::<_, Vec<u8>>(0),
                            )
                            .expect("failed to read blob");

                        bytes
                    })
                    .await
                    .expect("task failed")
                }
            })
            .collect::<Vec<_>>();

        futures::future::join_all(futures)
            .await
            .into_iter()
            .map(move |bytes| Ok(Blob::new(bytes)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob_storage_test_suite;
    use std::sync::{Arc, OnceLock};

    // Global storage instance that's initialized once and shared across all tests
    static TEST_STORAGE: OnceLock<(Arc<SqliteStorage>, tempfile::TempDir)> = OnceLock::new();

    fn get_test_storage() -> Arc<SqliteStorage> {
        let (storage, _temp_dir) = TEST_STORAGE.get_or_init(|| {
            let temp_dir = tempfile::tempdir().unwrap();
            let db_path = temp_dir.path().join("test.db");
            let storage = SqliteStorage::file(db_path.to_str().unwrap()).unwrap_or_else(|err| {
                eprintln!("ERROR: Failed to create SqliteStorage");
                eprintln!("Path: {:?}", db_path);
                eprintln!("Error: {}", err);
                eprintln!("Debug: {:?}", err);
                panic!("Cannot continue without database");
            });
            (Arc::new(storage), temp_dir)
        });
        Arc::clone(storage)
    }

    blob_storage_test_suite!(get_test_storage);
}
