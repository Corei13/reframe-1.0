use bincode::{Decode, Encode};
use hash::Hash;
use std::sync::OnceLock;

pub struct Blob<T> {
    parent: Option<Hash<T>>,
    bytes: OnceLock<Vec<u8>>,
    hash: OnceLock<Hash<T>>,
    content: OnceLock<T>,
}

impl<T: Encode + Decode<()>> Blob<T> {
    fn init() -> Self {
        Self {
            parent: None,
            bytes: OnceLock::new(),
            hash: OnceLock::new(),
            content: OnceLock::new(),
        }
    }

    pub fn with_parent(self, parent: Hash<T>) -> Self {
        if self.parent.is_some() {
            panic!("parent is None");
        }

        Self {
            parent: Some(parent),
            bytes: self.bytes,
            hash: self.hash,
            content: self.content,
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

    pub fn len(&self) -> usize {
        self.bytes.get().expect("bytes not set").len()
    }

    pub fn encode(content: &T) -> Vec<u8> {
        bincode::encode_to_vec(content, bincode::config::standard()).expect("failed to serialize")
    }

    pub fn decode(bytes: &[u8]) -> T {
        bincode::decode_from_slice(bytes, bincode::config::standard())
            .expect("failed to deserialize")
            .0
    }

    pub fn bytes(&self) -> &Vec<u8> {
        self.bytes.get_or_init(|| {
            let content = self.content.get().expect("content not set");
            Self::encode(content)
        })
    }

    pub fn hash(&self) -> Hash<T> {
        self.hash.get_or_init(|| Hash::hash(self.bytes())).clone()
    }

    pub fn content(&self) -> &T {
        self.content.get_or_init(|| {
            let bytes = self.bytes.get().expect("bytes not set");
            Self::decode(bytes)
        })
    }

    pub fn parent(&self) -> Option<Hash<T>> {
        self.parent.clone()
    }
}

impl<T: Encode + Decode<()>> From<T> for Blob<T> {
    fn from(content: T) -> Self {
        Blob::of(content)
    }
}

#[cfg(test)]
mod blob_tests {
    use super::*;
    use bincode::Decode;

    #[test]
    fn test_blob() {
        let content = "hello, world".to_string();
        let blob = Blob::of(content.clone());
        assert_eq!(blob.content(), &content);

        // try struct
        #[derive(Encode, Decode, Eq, PartialEq, Debug, Clone)]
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

        assert_eq!(person, *blob.content());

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

    #[test]
    fn test_enums() {
        #[derive(Encode, Decode, PartialEq, Eq, Debug, Clone)]
        enum E1 {
            Foo((u8, u8)),
            Bar((u8, u8, u8)),
            Baz((u8, u8, u8, u8, u8)),
            Qux((u8, u8, u8, u8)),
        }

        #[derive(Encode, Decode, PartialEq, Eq, Debug, Clone)]
        enum E2 {
            Foo((u8, u8)),
            Bar((u8, u8, u8)),
            Qux([u8; 2], u8, [(u8,); 1]),
        }

        let e1 = E1::Foo((1, 2));
        let b1 = Blob::of(e1.clone());
        let f1 = Blob::<E1>::new(b1.bytes().clone());
        assert_eq!(f1.content(), &e1);
        let g1 = Blob::<E2>::new(f1.bytes().clone());
        assert_eq!(*g1.content(), E2::Foo((1, 2)));

        let e2 = E1::Bar((1, 2, 3));
        let b2 = Blob::of(e2.clone());
        let f2 = Blob::<E1>::new(b2.bytes().clone());
        assert_eq!(f2.content(), &e2);
        let g2 = Blob::<E2>::new(f2.bytes().clone());
        assert_eq!(*g2.content(), E2::Bar((1, 2, 3)));

        let e3 = E1::Baz((1, 2, 3, 4, 5));
        let b3 = Blob::of(e3.clone());
        let f3 = Blob::<E1>::new(b3.bytes().clone());
        assert_eq!(f3.content(), &e3);
        let g3 = Blob::<E2>::new(f3.bytes().clone());
        assert_eq!(*g3.content(), E2::Qux([1, 2], 3, [(4,)]));

        let e4 = E1::Qux((1, 2, 3, 4));
        let b4 = Blob::of(e4.clone());
        let f4 = Blob::<E1>::new(b4.bytes().clone());
        assert_eq!(f4.content(), &e4);
        let g4 = Blob::<E2>::new(f4.bytes().clone());

        let p1 = std::panic::catch_unwind(|| g4.content());
        assert!(p1.is_err());
        let err = p1.unwrap_err();
        let msg = err
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| err.downcast_ref::<&str>().copied())
            .unwrap();
        assert!(msg.contains("failed to deserialize"));
    }
}
