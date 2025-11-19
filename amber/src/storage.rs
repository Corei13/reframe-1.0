use crate::Blob;
use bincode::{Decode, Encode};
use hash::Hash;
use std::future::Future;

pub mod sqlite;

pub mod delta {
    use super::{Blob, Decode, Diffable, Encode};

    pub trait Algorithm {
        fn compute_diff<T: Diffable>(this: &T, that: &T) -> Option<Self>
        where
            Self: Sized;
        fn apply_patch<T: Diffable>(base: &T, delta: &[Self]) -> Option<T>;
    }

    impl Algorithm for TextDelta {
        fn compute_diff<T: Diffable>(this: &T, that: &T) -> Option<Self> {
            let bytes = xdelta::encode(&Blob::encode(this), &Blob::encode(that));
            bytes.map(|bytes| TextDelta::XDelta(bytes))
        }

        fn apply_patch<T: Diffable>(base: &T, delta: &[Self]) -> Option<T> {
            // get the bytes

            todo!()
        }
    }

    /// DO NOT change enum order
    /// DO NOT change existing variants already in use
    /// ONLY add new variants at the end

    #[derive(Encode, Decode, PartialEq, Eq, Debug)]
    pub enum TextDelta {
        XDelta(Vec<u8>),
    }

    impl Diffable for TextDelta {
        type Delta = Self;

        // fn diff(&self, _other: &Self) -> Option<Self> {
        //     let delta = xdelta::encode(&Blob::encode(self), &Blob::encode(_other));

        //     delta.map(|bytes| Blob::decode(&bytes))
        // }

        // fn apply(&self, _deltas: &Vec<&Self>) -> Self {
        //     todo!()
        // }
    }
}

use delta::Algorithm;

pub trait Diffable: Encode + Decode<()> + Send + Sync {
    /// The type representing a delta/diff between two values
    type Delta: Diffable<Delta = Self::Delta> + delta::Algorithm;

    /// Compute the difference between self and other
    /// return None if we shouldn't store a diff
    fn diff(
        left: &Blob<Self>,
        right: &Blob<Self>,
    ) -> Result<Blob<Self::Delta>, Box<dyn std::error::Error + Send + Sync>> {
        todo!()
    }

    // Apply a delta to self, producing a new value
    fn apply(
        base: &Blob<Self>,
        deltas: &[Blob<Self::Delta>],
    ) -> Result<Blob<Self>, Box<dyn std::error::Error + Send + Sync>> {
        todo!()
    }
}

impl Diffable for String {
    type Delta = delta::TextDelta;
}

impl Diffable for Vec<u8> {
    type Delta = delta::TextDelta;
}

pub trait BlobStorage {
    fn write<T>(
        &self,
        blob: Blob<T>,
    ) -> impl Future<Output = Result<Hash<T>, Box<dyn std::error::Error + Send + Sync>>> + Send + Sync
    where
        T: Diffable + Send + Sync + 'static;

    fn read_many<T: Diffable + Send + Sync>(
        &self,
        hashes: Vec<Hash<T>>,
    ) -> impl Future<Output = Vec<Result<Blob<T>, Box<dyn std::error::Error + Send + Sync>>>> + Send + Sync;

    fn read<T: Diffable + Send + Sync>(
        &self,
        hash: Hash<T>,
    ) -> impl Future<Output = Result<Blob<T>, Box<dyn std::error::Error + Send + Sync>>> + Send + Sync
    {
        let blobs = self.read_many(vec![hash]);

        async {
            // assert vector have only one element
            let mut blobs = blobs.await;
            assert_eq!(blobs.len(), 1);
            let blob = blobs.pop().unwrap();
            blob
        }
    }
}

pub mod fixtures {
    pub const EMOJI_STR: &str = include_str!("../tests/fixtures/emoji.txt");
    pub const EMOJI_BYTES: &[u8] = include_bytes!("../tests/fixtures/emoji.txt");
    pub const IMAGE_BYTES: &[u8] = include_bytes!("../tests/fixtures/image.jpg");
    pub const PDF_BYTES: &[u8] = include_bytes!("../tests/fixtures/pdf.pdf");
}

#[macro_export]
macro_rules! blob_storage_test_suite {
    ($storage_factory:expr) => {
        use bincode::{Decode, Encode};
        use std::collections::HashMap;
        use $crate::{Diffable, delta::TextDelta};

        #[tokio::test]
        async fn test_write_and_read() {
            let storage = $storage_factory();
            let content = "hello, world".to_string();
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_big_text() {
            let storage = $storage_factory();
            let content = "a".repeat(1024 * 1024); // 1MB of 'a's
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_big_binary() {
            let storage = $storage_factory();
            let content = vec![0u8; 1024 * 1024]; // 1MB of zeros
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_emoji() {
            let storage = $storage_factory();
            let content = $crate::fixtures::EMOJI_STR.to_string();
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_emoji_binary() {
            let storage = $storage_factory();
            let content = $crate::fixtures::EMOJI_BYTES.to_vec();
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_many() {
            let storage = $storage_factory();
            let content1 = "hello, one".to_string();
            let content2 = "hello, two".to_string();
            let content3 = "hello, three".to_string();
            let hash1 = storage.write(content1.clone().into()).await.unwrap();
            let hash2 = storage.write(content2.clone().into()).await.unwrap();
            let hash3 = storage.write(content3.clone().into()).await.unwrap();
            let reads = storage
                .read_many(vec![hash1, hash2, hash3])
                .await
                .into_iter()
                .map(|blob| blob.unwrap())
                .collect::<Vec<_>>();
            assert_eq!(reads.len(), 3);
            assert_eq!(reads[0].content(), &content1);
            assert_eq!(reads[1].content(), &content2);
            assert_eq!(reads[2].content(), &content3);
        }

        #[tokio::test]
        async fn test_write_and_read_image_binary() {
            let storage = $storage_factory();
            let content = $crate::fixtures::IMAGE_BYTES.to_vec();
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_pdf_binary() {
            let storage = $storage_factory();
            let content = $crate::fixtures::PDF_BYTES.to_vec();
            let hash = storage.write(content.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &content);
        }

        #[tokio::test]
        async fn test_write_and_read_enum_variants() {
            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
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
                Many(Vec<Message>),
            }

            impl Diffable for Message {
                type Delta = TextDelta;
            }

            let storage = $storage_factory();

            let messages = Message::Many(vec![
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
            ]);

            let hash = storage.write(messages.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &messages);
        }

        #[tokio::test]
        async fn test_write_and_read_complex_nested() {
            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
            struct User {
                id: u64,
                name: String,
                email: Option<String>,
                tags: Vec<String>,
            }

            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
            struct APIResponse {
                status: u16,
                users: Vec<User>,
                metadata: HashMap<String, String>,
            }

            impl Diffable for APIResponse {
                type Delta = TextDelta;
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

            let hash = storage.write(response.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &response);
        }

        #[tokio::test]
        async fn test_write_and_read_binary_in_struct() {
            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
            struct Document {
                title: String,
                content: Vec<u8>,
                size: usize,
            }

            impl Diffable for Document {
                type Delta = TextDelta;
            }

            let storage = $storage_factory();

            let content = vec![0x89, 0x50, 0x4E, 0x47]; // PNG header bytes
            let doc = Document {
                title: "Image".to_string(),
                size: content.len(),
                content: content.clone(),
            };

            let hash = storage.write(doc.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &doc);
        }

        #[tokio::test]
        async fn test_write_and_read_large_dataset() {
            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
            struct Record {
                id: u64,
                data: String,
                values: Vec<f64>,
            }

            #[derive(Encode, Decode, PartialEq, Debug, Clone)]
            struct Dataset {
                records: Vec<Record>,
            }

            impl Diffable for Dataset {
                type Delta = TextDelta;
            }

            let storage = $storage_factory();

            // Create 1000 records
            let dataset = Dataset {
                records: (0..1000)
                    .map(|i| Record {
                        id: i,
                        data: format!("Record {}", i),
                        values: vec![i as f64, (i * 2) as f64, (i * 3) as f64],
                    })
                    .collect(),
            };

            let hash = storage.write(dataset.clone().into()).await.unwrap();
            let read = storage.read(hash).await.unwrap();
            assert_eq!(read.content(), &dataset);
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

                let handle =
                    tokio::spawn(async move { storage.write(data.clone().into()).await.unwrap() });

                handles.push(handle);
            }

            let mut hashes = vec![];
            for handle in handles {
                hashes.push(handle.await.unwrap());
            }

            // All hashes should be identical (content-addressed storage)
            let first_hash = hashes[0].clone();
            for hash in hashes {
                assert_eq!(hash, first_hash);
            }

            // Should only have written once due to INSERT OR IGNORE
            let read = storage.read(first_hash).await.unwrap();
            assert_eq!(read.content(), &data);
        }
    };
}
