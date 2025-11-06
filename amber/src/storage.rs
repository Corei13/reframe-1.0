use crate::Blob;
use hash::Hash;
use serde::{Serialize, de::DeserializeOwned};
use std::future::Future;

pub mod sqlite;

pub trait BlobStorage {
    fn write<T: Serialize + DeserializeOwned + Send + 'static>(
        &self,
        blob: Blob<T>,
    ) -> impl Future<Output = Hash<T>> + Send + '_;

    fn read<T: Serialize + DeserializeOwned + Send + 'static>(
        &self,
        hash: Hash<T>,
    ) -> impl Future<Output = Blob<T>> + Send + '_;
}
