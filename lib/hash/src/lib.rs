use bincode::{
    BorrowDecode, Decode, Encode,
    de::{BorrowDecoder, Decoder, read::Reader},
    enc::{Encoder, write::Writer},
    error::{DecodeError, EncodeError},
};
use blake3::HexError;
use std::{any::type_name, fmt, marker::PhantomData};

#[derive(PartialEq, Eq, Hash)]
pub struct Hash<T>(blake3::Hash, PhantomData<T>);

impl<T> Clone for Hash<T> {
    fn clone(&self) -> Self {
        Self(self.0, PhantomData)
    }
}

impl<T> Hash<T> {
    pub fn new(value: blake3::Hash) -> Self {
        Self(value, PhantomData)
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    pub fn hash(bytes: &[u8]) -> Self {
        let hash = blake3::hash(bytes);
        Hash::new(hash)
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Hash::new(blake3::Hash::from_bytes(bytes))
    }

    pub fn from_str(s: &str) -> Self {
        let hash = blake3::hash(s.as_bytes());
        Hash::new(hash)
    }

    pub fn from_hex(hex: &str) -> Result<Self, HexError> {
        let hash = blake3::Hash::from_hex(hex)?;
        Ok(Hash::new(hash))
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex().to_string()
    }

    pub fn cast<U>(&self) -> Hash<U> {
        Hash::new(self.0)
    }
}

impl<T> From<String> for Hash<T> {
    fn from(hex: String) -> Self {
        Hash::from_hex(&hex).unwrap()
    }
}

impl<T> Encode for Hash<T> {
    fn encode<E: Encoder>(&self, encoder: &mut E) -> Result<(), EncodeError> {
        encoder.writer().write(self.as_bytes())
    }
}

impl<T, Context> Decode<Context> for Hash<T> {
    fn decode<D: Decoder<Context = Context>>(decoder: &mut D) -> Result<Self, DecodeError> {
        let mut bytes = [0u8; 32];
        decoder.reader().read(&mut bytes)?;
        Ok(Hash::new(blake3::Hash::from_bytes(bytes)))
    }
}

impl<'de, T, Context> BorrowDecode<'de, Context> for Hash<T> {
    fn borrow_decode<D: BorrowDecoder<'de, Context = Context>>(
        decoder: &mut D,
    ) -> Result<Self, DecodeError> {
        let mut bytes = [0u8; 32];
        decoder.reader().read(&mut bytes)?;
        Ok(Hash::new(blake3::Hash::from_bytes(bytes)))
    }
}

// impl<T> Serialize for Hash<T> {
//     fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
//     where
//         S: serde::Serializer,
//     {
//         serializer.serialize_bytes(self.as_bytes())
//     }
// }

// impl<'d, T> Deserialize<'d> for Hash<T> {
//     fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
//     where
//         D: serde::Deserializer<'d>,
//     {
//         let value = <[u8; 32]>::deserialize(deserializer)?;
//         Ok(Self::new(blake3::Hash::from_bytes(value)))
//     }
// }

impl<T> fmt::Debug for Hash<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut type_name = type_name::<T>();
        // Strip common prefixes for cleaner output
        if let Some(stripped) = type_name.strip_prefix("alloc::vec::") {
            type_name = stripped;
        }
        if let Some(stripped) = type_name.strip_prefix("alloc::string::") {
            type_name = stripped;
        }

        let hex = self.0.to_hex();

        if hex.len() > 7 {
            write!(f, "#<{}>::({}...)", type_name, &hex[..7])
        } else {
            write!(f, "#<{}>::({})", type_name, &hex)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash() {
        let s = "hello, world".to_string();
        let hash1 = Hash::<()>::from_str(&s);
        assert_eq!(
            hash1,
            Hash::from_hex("a1a55887535397bf461902491c8779188a5dd1f8c3951b3d9cf6ecba194e87b0")
                .unwrap()
        );

        let hash2 = Hash::from_str("hello, world");
        assert_eq!(hash1, hash2);
    }

    // #[test]
    // fn test_serialize_and_deserialize() {
    //     let h1 = Hash::<Vec<i128>>::from_str("hello, world");
    //     let s1 = serde_json::to_string(&h1).unwrap();
    //     let h2 = serde_json::from_str::<Hash<Vec<i128>>>(&s1).unwrap();
    //     assert_eq!(h1, h2);
    // }

    #[test]
    fn test_debug() {
        let h1 = Hash::<Vec<i128>>::from_str("hello, world");
        assert_eq!(format!("{:?}", h1), "#<Vec<i128>>::(a1a5588...)");
    }

    #[test]
    fn test_hash_from_bytes() {
        let data = b"hello, world";
        let hash = Hash::<Vec<u8>>::hash(data);
        // BLAKE3 is deterministic
        let hash2 = Hash::<Vec<u8>>::hash(data);
        assert_eq!(hash, hash2);
    }

    #[test]
    fn test_clone_and_copy() {
        let h1 = Hash::<Vec<i128>>::from_str("hello, world");
        let h2 = h1.clone();
        let h3 = h1.clone();
        assert_eq!(h1, h2);
        assert_eq!(h1, h3);
        assert_eq!(h2, h3);
    }
}
