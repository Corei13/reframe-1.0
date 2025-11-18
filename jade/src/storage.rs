use amber::{Blob, BlobStorage, Diffable};
use bincode::{Decode, Encode};
use hash::Hash;
use r2d2_sqlite::{
    SqliteConnectionManager,
    rusqlite::{named_params, params},
};
pub struct JadeStorage<S: BlobStorage> {
    storage: S,
    pool: r2d2::Pool<SqliteConnectionManager>,
}

#[derive(Encode, Decode)]
struct Parent<T: Diffable> {
    hash: Hash<T>,
    delta: Hash<T::Delta>,
}

struct Object<T: Diffable> {
    hash: Hash<T>,
    depth: u32,
    parent: Option<Parent<T>>,
}

impl<S: BlobStorage> JadeStorage<S> {
    pub fn new(
        pool: r2d2::Pool<SqliteConnectionManager>,
        storage: S,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let conn = pool.get()?;

        conn.pragma_update(None, "journal_mode", "WAL")?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS object (
                hash BLOB PRIMARY KEY NOT NULL,
                depth INTEGER NOT NULL,
                parent BLOB
            )",
            [],
        )?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_object_depth ON object(depth)",
            [],
        )?;

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_object_parent ON object(parent)",
            [],
        )?;

        Ok(Self { pool, storage })
    }

    async fn write_object<T: Diffable>(
        &self,
        hash: Hash<T>,
        depth: u32,
        parent: Option<Parent<T>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let conn = self.pool.get()?;

        conn.execute(
            "INSERT OR IGNORE INTO object (hash, depth, parent) VALUES (:h, :d, :p)",
            named_params! {
                 ":h": hash.as_bytes(),
                 ":d": depth,
                 ":p": Blob::encode(&parent),
            },
        )?;

        Ok(())
    }

    async fn read_object<T: Diffable>(
        &self,
        hash: Hash<T>,
    ) -> Result<Object<T>, Box<dyn std::error::Error + Send + Sync>> {
        let conn = self.pool.get()?;

        let result = conn.query_row(
            "SELECT depth, parent FROM object WHERE hash = ?1",
            params![hash.as_bytes()],
            |_row| {
                let depth = _row.get::<_, u32>(0)?;
                let parent = Blob::<Option<Parent<T>>>::decode(&_row.get::<_, Vec<u8>>(1)?);

                Ok(Object {
                    hash: hash.clone(),
                    depth,
                    parent,
                })
            },
        );

        Ok(result?)
    }
}

impl<S: BlobStorage + Sync> BlobStorage for JadeStorage<S> {
    async fn write<T>(
        &self,
        blob: Blob<T>,
    ) -> Result<Hash<T>, Box<dyn std::error::Error + Send + Sync>>
    where
        T: Diffable + Send + Sync + 'static,
    {
        let mut depth = 0;

        let mut parent = match blob.parent() {
            None => None,
            Some(parent) => {
                let p = self.read_object(parent).await?;
                depth = p.depth + 1;
                Some(p)
            }
        };

        // move up until parent.depth is a strict prefix of depth
        while let Some(p) = parent.as_mut()
            && (depth & p.depth) != p.depth
        {
            parent = match &p.parent {
                None => None,
                Some(p) => Some(self.read_object(p.hash.clone()).await?),
            };
        }

        let parent = match parent {
            None => None,
            Some(p) => {
                let delta = blob
                    .content()
                    .diff(self.read(p.hash.clone()).await?.content());

                match delta {
                    None => None,
                    Some(delta) => Some(Parent {
                        hash: p.hash.clone(),
                        delta: self.storage.write(delta.into()).await?,
                    }),
                }
            }
        };

        if parent.is_none() {
            let hash = self.storage.write(blob).await?;
            self.write_object(hash.clone(), 1, None).await?;
            return Ok(hash);
        }

        self.write_object(blob.hash(), depth, parent).await?;

        Ok(blob.hash())
    }

    #[warn(unoptimized)]
    async fn read_many<T>(
        &self,
        hashes: Vec<Hash<T>>,
    ) -> Vec<Result<Blob<T>, Box<dyn std::error::Error + Send + Sync>>>
    where
        T: Diffable + Send + Sync,
    {
        let futures = hashes
            .into_iter()
            .map(async |hash| {
                let mut parts = vec![];
                let mut hash: Hash<T> = hash;
                let base_hash = loop {
                    let object = self.read_object(hash.clone()).await?;

                    match object.parent {
                        None => break object.hash,
                        Some(parent) => {
                            parts.push(parent.delta);
                            hash = parent.hash;
                        }
                    }
                };

                let base = self.storage.read(base_hash);

                if parts.is_empty() {
                    return base.await;
                }

                let delta_blobs = self
                    .storage
                    .read_many(parts)
                    .await
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()?;

                let mut delta_contents =
                    delta_blobs.iter().map(|b| b.content()).collect::<Vec<_>>();

                delta_contents.reverse();

                let content = base.await?.content().apply(&delta_contents);

                Ok(Blob::of(content))
            })
            .collect::<Vec<_>>();

        futures::future::join_all(futures).await
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use amber::{SqliteStorage, blob_storage_test_suite};
    use std::{
        // path::PathBuf,
        sync::{Arc, OnceLock},
    };

    // Global storage instance that's initialized once and shared across all tests
    static TEST_STORAGE: OnceLock<(Arc<JadeStorage<SqliteStorage>>, tempfile::TempDir)> =
        OnceLock::new();

    fn get_test_storage() -> Arc<JadeStorage<SqliteStorage>> {
        let (storage, _temp_dir) = TEST_STORAGE.get_or_init(|| {
            let temp_dir = tempfile::tempdir().unwrap();
            let db_path = temp_dir.path().join("test.db");

            // let db_path = PathBuf::from("/tmp/test-1.db");
            let pool =
                r2d2::Pool::new(SqliteConnectionManager::file(db_path.to_str().unwrap())).unwrap();

            let storage = SqliteStorage::new(pool.clone()).unwrap_or_else(|err| {
                eprintln!("ERROR: Failed to create SqliteStorage");
                eprintln!("Path: {:?}", db_path);
                eprintln!("Error: {}", err);
                eprintln!("Debug: {:?}", err);
                panic!("Cannot continue without database");
            });

            (Arc::new(JadeStorage::new(pool, storage).unwrap()), temp_dir)
        });
        Arc::clone(storage)
    }

    blob_storage_test_suite!(get_test_storage);
}
