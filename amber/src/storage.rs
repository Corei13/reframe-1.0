use crate::Blob;
use hash::Hash;
use serde::{Serialize, de::DeserializeOwned};
use std::future::Future;

pub mod sqlite;

pub trait BlobStorage {
    fn write<T>(&self, blob: Blob<T>) -> impl Future<Output = Hash<T>> + Send + Sync
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static;

    fn read<T: Serialize + DeserializeOwned + Send + Sync>(
        &self,
        hash: &Hash<T>,
    ) -> impl Future<Output = Blob<T>> + Send + Sync;
}

#[macro_export]
macro_rules! blob_storage_test_suite {
    ($storage_factory:expr) => {
        use serde::Deserialize;
        use std::collections::HashMap;

        #[tokio::test]
        async fn test_write_and_read() {
            let storage = $storage_factory();
            let content = "hello, world".to_string();
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_big_text() {
            let storage = $storage_factory();
            let content = "a".repeat(1024 * 1024); // 1MB of 'a's
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_big_binary() {
            let storage = $storage_factory();
            let content = vec![0u8; 1024 * 1024]; // 1MB of zeros
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_emoji() {
            let storage = $storage_factory();
            let content = std::fs::read_to_string("tests/fixtures/emoji.txt").unwrap();
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_emoji_binary() {
            let storage = $storage_factory();
            let content = std::fs::read("tests/fixtures/emoji.txt").unwrap();
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_image_binary() {
            let storage = $storage_factory();
            let content = std::fs::read("tests/fixtures/image.jpg").unwrap();
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_pdf_binary() {
            let storage = $storage_factory();
            let content = std::fs::read("tests/fixtures/pdf.pdf").unwrap();
            let hash = storage.write(content.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_hashmap() {
            let storage = $storage_factory();

            let mut settings = HashMap::new();
            settings.insert("theme".to_string(), "dark".to_string());
            settings.insert("language".to_string(), "en".to_string());
            settings.insert("timezone".to_string(), "UTC".to_string());

            let hash = storage.write(settings.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &settings);
        }

        #[tokio::test]
        async fn test_write_and_read_enum_variants() {
            #[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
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

            let storage = $storage_factory();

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

            let hash = storage.write(messages.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &messages);
        }

        #[tokio::test]
        async fn test_write_and_read_complex_nested() {
            #[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
            struct User {
                id: u64,
                name: String,
                email: Option<String>,
                tags: Vec<String>,
            }

            #[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
            struct APIResponse {
                status: u16,
                users: Vec<User>,
                metadata: HashMap<String, String>,
            }

            let storage = $storage_factory();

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

            let hash = storage.write(response.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &response);
        }

        #[tokio::test]
        async fn test_write_and_read_binary_in_struct() {
            #[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
            struct Document {
                title: String,
                content: Vec<u8>,
                size: usize,
            }

            let storage = $storage_factory();

            let content = vec![0x89, 0x50, 0x4E, 0x47]; // PNG header bytes
            let doc = Document {
                title: "Image".to_string(),
                size: content.len(),
                content: content.clone(),
            };

            let hash = storage.write(doc.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &doc);
        }

        #[tokio::test]
        async fn test_write_and_read_large_dataset() {
            #[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
            struct Record {
                id: u64,
                data: String,
                values: Vec<f64>,
            }

            let storage = $storage_factory();

            // Create 1000 records
            let records: Vec<Record> = (0..1000)
                .map(|i| Record {
                    id: i,
                    data: format!("Record {}", i),
                    values: vec![i as f64, (i * 2) as f64, (i * 3) as f64],
                })
                .collect();

            let hash = storage.write(records.clone().into()).await;
            let read = storage.read(&hash).await;
            assert_eq!(read.content(), &records);
        }

        #[tokio::test]
        async fn test_concurrent_writes_same_data() {
            let storage = $storage_factory();

            let data = "test data".to_string();

            // Write the same data concurrently from multiple tasks
            let mut handles = vec![];
            for _ in 0..10 {
                let storage = Arc::clone(&storage);
                let data = data.clone();

                let handle = tokio::spawn(async move { storage.write(data.clone().into()).await });

                handles.push(handle);
            }

            let mut hashes = vec![];
            for handle in handles {
                hashes.push(handle.await.unwrap());
            }

            // All hashes should be identical (content-addressed storage)
            let first_hash = hashes[0].clone();
            for hash in &hashes {
                assert_eq!(*hash, first_hash);
            }

            // Should only have written once due to INSERT OR IGNORE
            let read = storage.read(&first_hash).await;
            assert_eq!(read.content(), &data);
        }
    };
}
