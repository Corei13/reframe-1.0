use hash::Hash;
use serde::{Serialize, de::DeserializeOwned};
use std::cell::OnceCell;
use std::marker::PhantomData;

pub struct Blob<T> {
    bytes: Vec<u8>,
    parent: Option<Hash<T>>,
    _hash: OnceCell<Hash<T>>,
    _kind: PhantomData<T>,
}

impl<T: Serialize + DeserializeOwned> Blob<T> {
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            parent: None,
            _hash: OnceCell::new(),
            _kind: PhantomData,
        }
    }

    pub fn of(content: &T) -> Self {
        let bytes = bincode::serde::encode_to_vec(content, bincode::config::standard())
            .expect("failed to serialize");

        Self::new(bytes)
    }

    pub fn hash(&self) -> Hash<T> {
        *self._hash.get_or_init(|| Hash::from_bytes(&self.bytes))
    }

    pub fn content(&self) -> T {
        let content = bincode::serde::decode_from_slice(&self.bytes, bincode::config::standard())
            .expect("failed to deserialize")
            .0;
        content
    }

    pub fn bytes(&self) -> &Vec<u8> {
        &self.bytes
    }
}

#[cfg(test)]
mod blob_tests {
    use super::*;
    use serde::Deserialize;

    #[test]
    fn test_blob() {
        let content = "hello, world".to_string();
        let blob = Blob::of(&content);
        assert_eq!(blob.content(), content);

        // try struct
        #[derive(Serialize, Deserialize, Eq, PartialEq, Debug)]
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

        let blob = Blob::of(&person);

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

        let h2 = Blob::of(&person2).hash();
        assert_eq!(h1, h2);

        let blob3 = Blob::<Person>::new(blob.bytes().clone());
        assert_eq!(blob3.hash(), h1);
        assert_eq!(blob3.content(), person);
    }
}
