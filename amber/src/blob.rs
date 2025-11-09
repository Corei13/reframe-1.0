use hash::Hash;
use serde::{Serialize, de::DeserializeOwned};
use std::sync::OnceLock;

pub struct Blob<T> {
    parent: Option<Hash<T>>,
    bytes: OnceLock<Vec<u8>>,
    hash: OnceLock<Hash<T>>,
    content: OnceLock<T>,
}

impl<T: Serialize + DeserializeOwned> Blob<T> {
    fn init() -> Self {
        Self {
            parent: None,
            bytes: OnceLock::new(),
            hash: OnceLock::new(),
            content: OnceLock::new(),
        }
    }

    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        let blob = Self::init();
        blob.bytes.set(bytes.into()).expect("failed to set bytes");
        blob
    }

    pub fn of(content: T) -> Self {
        let blob = Self::init();

        if blob.content.set(content).is_err() {
            panic!("failed to set content");
        }

        blob
    }

    pub fn bytes(&self) -> &Vec<u8> {
        self.bytes.get_or_init(|| {
            let content = self.content.get().expect("content not set");
            let bytes = bincode::serde::encode_to_vec(content, bincode::config::standard())
                .expect("failed to serialize");
            bytes
        })
    }

    pub fn hash(&self) -> &Hash<T> {
        self.hash.get_or_init(|| Hash::hash(self.bytes()))
    }

    pub fn content(&self) -> &T {
        self.content.get_or_init(|| {
            let bytes = self.bytes.get().expect("bytes not set");
            let content = bincode::serde::decode_from_slice(bytes, bincode::config::standard())
                .expect("failed to deserialize")
                .0;
            content
        })
    }

    pub fn parent(&self) -> Option<&Hash<T>> {
        self.parent.as_ref()
    }
}

impl<T: Serialize + DeserializeOwned> From<T> for Blob<T> {
    fn from(content: T) -> Self {
        Blob::of(content)
    }
}

#[cfg(test)]
mod blob_tests {
    use super::*;
    use serde::Deserialize;

    #[test]
    fn test_blob() {
        let content = "hello, world".to_string();
        let blob = Blob::of(content.clone());
        assert_eq!(blob.content(), &content);

        // try struct
        #[derive(Serialize, Deserialize, Eq, PartialEq, Debug, Clone)]
        struct Person {
            name: String,
            age: u32,
            children: Vec<Person>,
        }

        let person = Person {
            name: "Alice".to_string(),
            age: 30,
            children: vec![
                Person {
                    name: "Bob".to_string(),
                    age: 20,
                    children: vec![],
                },
                Person {
                    name: "Charlie".to_string(),
                    age: 10,
                    children: vec![],
                },
            ],
        };

        let blob = Blob::of(person.clone());

        assert_eq!(
            serde_json::to_string(&person).unwrap(),
            serde_json::to_string(&blob.content()).unwrap()
        );

        let h1 = blob.hash();
        assert_eq!(h1.to_hex()[..7], "0af75d7".to_string());

        let person2 = Person {
            children: vec![
                Person {
                    name: "Bob".to_string(),
                    age: 20,
                    children: vec![],
                },
                Person {
                    name: "Charlie".to_string(),
                    age: 10,
                    children: vec![],
                },
            ],
            name: "Alice".to_string(),
            age: 30,
        };

        let blob2 = Blob::of(person2);
        let h2 = blob2.hash();
        assert_eq!(h1, h2);

        let blob3 = Blob::<Person>::new(blob.bytes().clone());
        assert_eq!(blob3.hash(), h1);
        assert_eq!(blob3.content(), &person);
    }
}
