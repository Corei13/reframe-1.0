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

#[derive(Encode, Decode, Debug)]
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

        conn.query_row(
            "SELECT depth FROM object WHERE hash = ?1",
            params![hash.as_bytes()],
            |row| row.get::<_, u32>(0),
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
        let mut depth = 1;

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
                let delta = T::Delta::diff(blob, self.read(p.hash.clone()).await);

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
            self.write_object(hash.clone(), depth, None).await?;
            let read = self.read_object(hash.clone()).await?;
            if read.depth != depth {
                panic!(
                    "[DEPTH MISPATCH] expected {:?}, got {:?}",
                    depth, read.depth
                );
            }
            return Ok(hash);
        }

        self.write_object(blob.hash(), depth, parent).await?;
        let read = self.read_object(blob.hash()).await?;
        if read.depth != depth {
            panic!(
                "[DEPTH MISPATCH] expected {:?}, got {:?}",
                depth, read.depth
            );
        }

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
                let mut parent = None;
                let base_hash = loop {
                    let object = self.read_object(hash.clone()).await?;

                    match object.parent {
                        None => break object.hash,
                        Some(p) => {
                            if parent.is_none() {
                                parent = Some(p.hash.clone())
                            }

                            parts.push(p.delta);
                            hash = p.hash;
                        }
                    }
                };

                let base = self.storage.read(base_hash);

                if parts.is_empty() {
                    return base.await;
                }

                let deltas = self
                    .storage
                    .read_many(parts)
                    .await
                    .into_iter()
                    .collect::<Result<Vec<_>, _>>()?;

                deltas.reverse();

                // let content = base.await?.apply(&delta_blobs);
                let content = T::Delta::apply(base, deltas);

                let mut blob = Blob::of(content);
                if let Some(parent) = parent {
                    blob = blob.with_parent(parent)
                };

                Ok(blob)
            })
            .collect::<Vec<_>>();

        futures::future::join_all(futures).await
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use amber::{SqliteStorage, blob_storage_test_suite};
    use rand::Rng;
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

    #[tokio::test]
    async fn test_write_and_read_objects() {
        let storage = get_test_storage();

        let h1 = Hash::<Vec<u8>>::from_str("hello, one");
        storage.write_object(h1.clone(), 1, None).await.unwrap();
        let o1 = storage.read_object(h1.clone()).await.unwrap();
        assert_eq!(o1.hash, h1);
        assert_eq!(o1.depth, 1);
        assert!(o1.parent.is_none());

        let h2 = Hash::<Vec<u8>>::from_str("hello, two");
        let delta = Hash::<<Vec<u8> as Diffable>::Delta>::from_str("-one + two");
        storage
            .write_object(
                h2.clone(),
                2,
                Some(Parent {
                    hash: h1.clone(),
                    delta: delta.clone(),
                }),
            )
            .await
            .unwrap();
        let o2 = storage.read_object(h2.clone()).await.unwrap();
        let p2 = &o2.parent.unwrap();
        assert_eq!(o2.hash, h2);
        assert_eq!(o2.depth, 2);
        assert_eq!(&p2.hash, &h1);
        assert_eq!(&p2.delta, &delta);
    }

    #[tokio::test]
    async fn test_with_parent() {
        let storage = get_test_storage();

        let one = Blob::of("hello there, one".to_string());
        let one_hash = storage.write(one).await.unwrap();

        let two = Blob::of("hello there, two".to_string()).with_parent(one_hash.clone());
        let two_hash = storage.write(two).await.unwrap();

        let three = Blob::of("hello there, three".to_string()).with_parent(two_hash.clone());
        let three_hash = storage.write(three).await.unwrap();

        let three_read = storage.read(three_hash.clone()).await.unwrap();
        assert_eq!(three_read.content(), &"hello there, three".to_string());

        let three_object = storage.read_object(three_hash.clone()).await.unwrap();
        assert_eq!(three_object.depth, 3);
    }

    async fn test_write_and_read_with_1024_depth() {
        let storage = get_test_storage();

        let mut bytes = vec![0; 8192];
        for byte in bytes.iter_mut() {
            *byte = rand::rng().random_range(0..=255);
        }

        let mut hashes = vec![];
        hashes.push(storage.write(Blob::of(bytes.clone())).await.unwrap());

        let max_depth = 32;

        for _ in 1..max_depth {
            // take random 16 slices of bytes with length 64, and make random changes to them

            for _ in 0..16 {
                let start = rand::rng().random_range(0..=8192 - 64);
                let end = start + 64;
                for byte in &mut bytes[start..end] {
                    *byte = rand::rng().random_range(0..=255);
                }
            }

            hashes.push(
                storage
                    .write(Blob::of(bytes.clone()).with_parent(hashes.last().unwrap().clone()))
                    .await
                    .unwrap(),
            );
        }

        let blobs = storage.read_many(hashes.clone()).await;
        assert_eq!(blobs.len(), max_depth);

        for i in 0..max_depth {
            let blob = blobs[i].as_ref().unwrap();
            let object = storage.read_object(blob.hash()).await.unwrap();
            eprintln!("blob<{}>: {:?}", i, blob.hash());
            eprintln!("parent<{}>: {:?}", i, blob.parent());
            eprintln!("depth<{}>: {:?}", i, object.depth);
            eprintln!("parent<{}>: {:?}", i, object.parent);

            assert_eq!(blob.hash(), hashes[i].clone());

            let p = if i == 0 { 0 } else { i & (i - 1) };
            assert_eq!(
                object.parent.map(|p| p.hash),
                if p == 0 {
                    None
                } else {
                    Some(hashes[p].clone())
                }
            );
        }
    }
}
