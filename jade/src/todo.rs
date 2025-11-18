use diff_match_patch_rs::{DiffMatchPatch, Efficient, Error, PatchInput};
use hash::Hash;
use std::cell::OnceCell;
use std::marker::PhantomData;

pub struct Blob<T> {
    bytes: Vec<u8>,
    _hash: OnceCell<Hash<T>>,
    _kind: PhantomData<T>,
}

pub trait Diffable: Serialize + DeserializeOwned {
    /// The type representing a delta/diff between two values
    type Delta: Serialize + DeserializeOwned;

    /// Compute the difference between self and other
    fn diff(&self, other: &Self) -> Self::Delta;

    // Apply a delta to self, producing a new value
    // fn apply(&self, delta: &Self::Delta) -> Self;
}

// todo: move this to a macro when we will
// have more structured diff implementations
impl<T: Serialize + DeserializeOwned> Diffable for T {
    type Delta = Vec<u8>;

    fn diff(&self, other: &Self) -> Self::Delta {
        todo!("implement diff")
    }
}

struct Pack<T: Diffable> {
    parent: Option<Hash<T>>,
    depth: u32,
    first: Hash<T>,
    delta: Vec<Hash<T::Delta>>,
}

pub struct Storage {}

impl Storage {
    async fn read_pack<T: Diffable>(&self, hash: Hash<T>) -> Pack<T> {
        todo!("implement read_pack")
    }

    async fn write_pack<T: Diffable>(&self, hash: Hash<T>, pack: Pack<T>) {
        todo!("implement write_pack")
    }

    async fn read_bytes(&self, hashes: &[Hash<()>]) -> Vec<Vec<u8>> {
        todo!("implement read_bytes")
    }

    // todo: this is a potential performance bottleneck
    // cache the blobs w.r.t their hashes
    async fn read_blobs<T: Diffable>(&self, hashes: &[Hash<T>]) -> Vec<Blob<T>> {
        let byteses = self
            .read_bytes(&hashes.iter().map(|h| h.cast::<()>()).collect::<Vec<_>>())
            .await;
        byteses.into_iter().map(|bytes| Blob::new(bytes)).collect()
    }

    async fn write_blob<T: Diffable>(&self, blob: Blob<T>) -> Hash<T> {
        todo!("implement write_blob")
    }

    fn apply_delta<T: Diffable>(&self, prev: &T, delta: &T::Delta) -> T {
        todo!("implement apply_delta")
    }

    // join<T>(first: Content<T>, delta: T::Delta[]) {
    fn join<T: Diffable>(&self, first: &Blob<T>, deltas: &Vec<Blob<T::Delta>>) -> Blob<T> {
        todo!("implement join")
    }

    pub async fn write<T: Diffable>(&self, blob: Blob<T>, parent: Option<Hash<T>>) -> Hash<T> {
        let hash = blob.hash();
        let bytes = blob.bytes();

        let parent = match parent {
            None => {
                self.write_pack(
                    hash,
                    Pack {
                        parent: None,
                        depth: 1,
                        first: self.write_blob(blob).await,
                        delta: vec![],
                    },
                )
                .await;

                return hash;
            }
            Some(p) => p,
        };

        // there are a TON of optimization opportunities
        // here, because a lot of the computations are
        // only dependent on parent and its depth, which
        // can be cached in the parent even before we
        // start to know anything about the new blob
        // we can keep a cache from parent to `common`,
        // while also keeping blobs hot in another cache

        let prev = self.read_pack(parent).await;
        let depth = prev.depth + 1;
        let common_bits = (depth & (depth - 1)).count_ones() as usize;

        let common = match common_bits {
            0 => {
                self.write_pack(
                    hash,
                    Pack {
                        parent: Some(parent),
                        depth,
                        first: self.write_blob(blob).await,
                        delta: vec![],
                    } as Pack<T>,
                )
                .await;

                return hash;
            }
            _ => {
                // const common = prev.delta.slice(0, commonBits - 1);
                &prev.delta[0..(common_bits - 1)]
            }
        };

        let mut hashes = vec![prev.first.cast::<()>()];
        hashes.extend_from_slice(&common.iter().map(|h| h.cast::<()>()).collect::<Vec<_>>());

        let mut blobs_iter = self.read_blobs(&hashes).await.into_iter();

        let first = Blob::<T>::new(blobs_iter.next().unwrap().bytes().clone()).content();

        // this can be optimized by querying the blob directly
        // however at the cost of additional storage
        let common_content = blobs_iter.fold(first, |acc, blob| {
            let delta = Blob::<T::Delta>::new(blob.bytes().clone()).content();
            self.apply_delta(&acc, &delta)
        });

        let delta = common_content.diff(&blob.content());

        self.write_pack(
            hash,
            Pack {
                parent: Some(parent),
                depth,
                first: prev.first,
                delta: [common, &[self.write_blob(Blob::of(&delta)).await]].concat(),
            },
        )
        .await;

        // await this.#kv.set(["blobs", hash], new t.Blob(bytes, headers));

        hash
    }

    pub async fn read<T: Diffable>(&self, _hash: Hash<T>) -> Blob<T> {
        todo!("implement read")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_write_and_read() {
        let storage = Storage {};
        let content = "hello, world".to_string();
        let hash = storage.write(Blob::of(&content), None).await;
        let read = storage.read(hash).await;
        assert_eq!(read.content(), content);
    }
}
