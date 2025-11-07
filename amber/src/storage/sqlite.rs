use super::{Blob, BlobStorage};
use hash::Hash;
use serde::{Serialize, de::DeserializeOwned};
use std::future::Future;

pub struct SqliteStorage {
    pool: r2d2::Pool<r2d2_sqlite::SqliteConnectionManager>,
}

impl SqliteStorage {
    fn new(
        manager: r2d2_sqlite::SqliteConnectionManager,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let pool = r2d2::Pool::new(manager)?;

        // Initialize the schema
        let conn = pool.get()?;

        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS blob (
                hash TEXT PRIMARY KEY,
                data BLOB NOT NULL,
                created_at INTEGER NOT NULL DEFAULT (unixepoch())
            )",
            [],
        )?;
        conn.execute("CREATE INDEX IF NOT EXISTS idx_blob_hash ON blob(hash)", [])?;

        Ok(Self { pool })
    }

    pub fn memory() -> Result<Self, Box<dyn std::error::Error>> {
        Self::new(r2d2_sqlite::SqliteConnectionManager::memory())
    }

    pub fn file(path: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new(r2d2_sqlite::SqliteConnectionManager::file(path))
    }
}

impl BlobStorage for SqliteStorage {
    fn write<T>(&self, blob: Blob<T>) -> impl Future<Output = Hash<T>> + Send + Sync
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
    {
        async move {
            let pool = self.pool.clone();
            tokio::task::spawn_blocking(move || {
                let hash = blob.hash();
                let hex = hash.to_hex();
                let bytes = blob.bytes();

                let conn = pool.get().expect("failed to get connection");
                conn.execute(
                    "INSERT OR IGNORE INTO blob (hash, data) VALUES (?1, ?2)",
                    rusqlite::params![hex, bytes],
                )
                .expect("failed to write blob");

                hash.cast()
            })
            .await
            .expect("task failed")
        }
    }

    fn read<T: Serialize + DeserializeOwned + Send + Sync>(
        &self,
        hash: &Hash<T>,
    ) -> impl Future<Output = Blob<T>> + Send + Sync {
        async move {
            let pool = self.pool.clone();
            let hex = hash.to_hex();

            let data = tokio::task::spawn_blocking(move || {
                let conn = pool.get().expect("failed to get connection");
                conn.query_row(
                    "SELECT data FROM blob WHERE hash = ?1",
                    rusqlite::params![hex],
                    |row| row.get::<_, Vec<u8>>(0),
                )
                .expect("failed to read blob")
            })
            .await
            .expect("task failed");

            Blob::new(data)
        }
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
