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
    fn write<T: Serialize + DeserializeOwned + Send>(
        &self,
        blob: Blob<T>,
    ) -> impl Future<Output = Hash<T>> + Send {
        async move {
            let hash = blob.hash();
            let hash_hex = hash.to_hex();
            let data = blob.bytes().clone();

            let pool = self.pool.clone();
            tokio::task::spawn_blocking(move || {
                let conn = pool.get().expect("failed to get connection");
                conn.execute(
                    "INSERT OR IGNORE INTO blob (hash, data) VALUES (?1, ?2)",
                    rusqlite::params![hash_hex, data],
                )
                .expect("failed to write blob");
            })
            .await
            .expect("task failed");

            hash
        }
    }

    async fn read<T: Serialize + DeserializeOwned>(&self, hash: Hash<T>) -> Blob<T> {
        let hash_hex = hash.to_hex();
        let pool = self.pool.clone();

        let data = tokio::task::spawn_blocking(move || {
            let conn = pool.get().expect("failed to get connection");
            conn.query_row(
                "SELECT data FROM blob WHERE hash = ?1",
                rusqlite::params![hash_hex],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .expect("failed to read blob")
        })
        .await
        .expect("task failed");

        Blob::new(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::{
        collections::HashMap,
        sync::{Arc, OnceLock},
    };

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

    #[tokio::test]
    async fn test_write_and_read() {
        let storage = get_test_storage();
        let content = "hello, world".to_string();
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_big_text() {
        let storage = get_test_storage();
        let content = "a".repeat(1024 * 1024); // 1MB of 'a's
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_big_binary() {
        let storage = get_test_storage();
        let content = vec![0u8; 1024 * 1024]; // 1MB of zeros
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_emoji() {
        let storage = get_test_storage();
        let content = std::fs::read_to_string("tests/fixtures/emoji.txt").unwrap();
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_emoji_binary() {
        let storage = get_test_storage();
        let content = std::fs::read("tests/fixtures/emoji.txt").unwrap();
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_image_binary() {
        let storage = get_test_storage();
        let content = std::fs::read("tests/fixtures/image.jpg").unwrap();
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_pdf_binary() {
        let storage = get_test_storage();
        let content = std::fs::read("tests/fixtures/pdf.pdf").unwrap();
        let hash = storage.write(Blob::of(&content)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }

    #[tokio::test]
    async fn test_write_and_read_hashmap() {
        let storage = get_test_storage();

        let mut settings = HashMap::new();
        settings.insert("theme".to_string(), "dark".to_string());
        settings.insert("language".to_string(), "en".to_string());
        settings.insert("timezone".to_string(), "UTC".to_string());

        let hash = storage.write(Blob::of(&settings)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), settings);
    }

    #[tokio::test]
    async fn test_write_and_read_enum_variants() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        enum Message {
            Text(String),
            Image {
                url: String,
                width: u32,
                height: u32,
            },
            Video {
                url: String,
                duration: u64,
            },
        }

        let storage = get_test_storage();

        let messages = vec![
            Message::Text("Hello".to_string()),
            Message::Image {
                url: "https://example.com/img.jpg".to_string(),
                width: 1920,
                height: 1080,
            },
            Message::Video {
                url: "https://example.com/vid.mp4".to_string(),
                duration: 120,
            },
        ];

        let hash = storage.write(Blob::of(&messages)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), messages);
    }

    #[tokio::test]
    async fn test_write_and_read_complex_nested() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct User {
            id: u64,
            name: String,
            email: Option<String>,
            tags: Vec<String>,
        }

        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct APIResponse {
            status: u16,
            users: Vec<User>,
            metadata: HashMap<String, String>,
        }

        let storage = get_test_storage();

        let mut metadata = HashMap::new();
        metadata.insert("version".to_string(), "1.0".to_string());

        let response = APIResponse {
            status: 200,
            users: vec![
                User {
                    id: 1,
                    name: "Alice".to_string(),
                    email: Some("alice@example.com".to_string()),
                    tags: vec!["admin".to_string(), "verified".to_string()],
                },
                User {
                    id: 2,
                    name: "Bob".to_string(),
                    email: None,
                    tags: vec!["user".to_string()],
                },
            ],
            metadata,
        };

        let hash = storage.write(Blob::of(&response)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), response);
    }

    #[tokio::test]
    async fn test_write_and_read_binary_in_struct() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Document {
            title: String,
            content: Vec<u8>,
            size: usize,
        }

        let storage = get_test_storage();

        let content = vec![0x89, 0x50, 0x4E, 0x47]; // PNG header bytes
        let doc = Document {
            title: "Image".to_string(),
            size: content.len(),
            content: content.clone(),
        };

        let hash = storage.write(Blob::of(&doc)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), doc);
    }

    #[tokio::test]
    async fn test_write_and_read_large_dataset() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Record {
            id: u64,
            data: String,
            values: Vec<f64>,
        }

        let storage = get_test_storage();

        // Create 1000 records
        let records: Vec<Record> = (0..1000)
            .map(|i| Record {
                id: i,
                data: format!("Record {}", i),
                values: vec![i as f64, (i * 2) as f64, (i * 3) as f64],
            })
            .collect();

        let hash = storage.write(Blob::of(&records)).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), records);
    }

    #[tokio::test]
    async fn test_concurrent_writes_same_data() {
        let storage = get_test_storage();

        let data = "test data".to_string();

        // Write the same data concurrently from multiple tasks
        let mut handles = vec![];
        for _ in 0..10 {
            let storage = Arc::clone(&storage);
            let data = data.clone();

            let handle = tokio::spawn(async move { storage.write(Blob::of(&data)).await });

            handles.push(handle);
        }

        let mut hashes = vec![];
        for handle in handles {
            hashes.push(handle.await.unwrap());
        }

        // All hashes should be identical (content-addressed storage)
        let first_hash = hashes[0];
        for hash in &hashes {
            assert_eq!(*hash, first_hash);
        }

        // Should only have written once due to INSERT OR IGNORE
        let read = storage.read(first_hash).await;
        assert_eq!(read.content(), data);
    }
}
