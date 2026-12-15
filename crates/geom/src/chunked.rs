//! Fixed-length per-point data shared between undo states (D54).
//!
//! A snapshot shares the table itself. The first write after a snapshot
//! copies that small table and the affected chunk. Further writes to the
//! same chunk are in place. Chunk boundaries are private to memory.

use std::sync::Arc;

/// Values per chunk. A chunk of three-component f32 offsets is 48 KiB.
pub const CHUNK_SIZE: usize = 4096;

#[derive(Clone, Debug, Default)]
pub struct Chunked<T> {
    chunks: Arc<[Arc<[T]>]>,
    len: usize,
}

/// Shared chunks compare by address first: an untouched undo state or a
/// panel's copy costs nothing to compare, however many points it holds.
impl<T: PartialEq> PartialEq for Chunked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && (Arc::ptr_eq(&self.chunks, &other.chunks)
                || self
                    .chunks
                    .iter()
                    .zip(other.chunks.iter())
                    .all(|(a, b)| Arc::ptr_eq(a, b) || a == b))
    }
}

impl<T> Chunked<T> {
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[must_use]
    pub fn get(&self, index: usize) -> Option<&T> {
        self.chunks.get(index / CHUNK_SIZE)?.get(index % CHUNK_SIZE)
    }

    /// Contiguous runs in point order for bulk operations such as saving.
    /// Only the last run can be short.
    pub fn chunks(&self) -> impl ExactSizeIterator<Item = &[T]> {
        self.chunks.iter().map(AsRef::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks().flatten()
    }

    /// Whether both share every chunk (no value was written since one was
    /// copied from the other).
    #[must_use]
    pub fn shares(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.chunks, &other.chunks)
    }
}

impl<T: Clone> Chunked<T> {
    /// A uniform layer can share one full chunk even within a snapshot.
    #[must_use]
    pub fn filled(len: usize, value: T) -> Self {
        let mut chunks = Vec::with_capacity(len.div_ceil(CHUNK_SIZE));
        if len >= CHUNK_SIZE {
            chunks.resize(len / CHUNK_SIZE, Arc::from(vec![value.clone(); CHUNK_SIZE]));
        }
        let tail = len % CHUNK_SIZE;
        if tail != 0 {
            chunks.push(Arc::from(vec![value; tail]));
        }
        Self {
            chunks: chunks.into(),
            len,
        }
    }

    /// Keep a coarser level's original points, sharing all full chunks.
    #[must_use]
    pub fn prefix(&self, len: usize) -> Option<Self> {
        if len > self.len {
            return None;
        }
        let mut chunks = self.chunks[..len.div_ceil(CHUNK_SIZE)].to_vec();
        if let Some(last) = chunks.last_mut() {
            let tail = len % CHUNK_SIZE;
            if tail != 0 && last.len() != tail {
                *last = Arc::from(&last[..tail]);
            }
        }
        Some(Self {
            chunks: chunks.into(),
            len,
        })
    }

    /// An invalid index never detaches the table or a chunk.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut T> {
        if index >= self.len {
            return None;
        }
        let chunk = &mut Arc::make_mut(&mut self.chunks)[index / CHUNK_SIZE];
        Some(&mut Arc::make_mut(chunk)[index % CHUNK_SIZE])
    }
}

impl<T: Clone> From<Vec<T>> for Chunked<T> {
    fn from(values: Vec<T>) -> Self {
        values.as_slice().into()
    }
}

impl<T: Clone> From<&[T]> for Chunked<T> {
    fn from(values: &[T]) -> Self {
        Self {
            chunks: values.chunks(CHUNK_SIZE).map(Arc::from).collect(),
            len: values.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]

    use super::*;
    use glam::Vec3;
    use proptest::prelude::*;

    #[test]
    fn a_stroke_detaches_just_the_chunks_it_touches_once() {
        let before = Chunked::filled(1_000_000, Vec3::ZERO);
        let mut after = before.clone();
        assert!(after.get_mut(before.len()).is_none());
        assert!(after.get_mut(usize::MAX).is_none());
        assert!(Arc::ptr_eq(&before.chunks, &after.chunks));

        *after.get_mut(CHUNK_SIZE - 1).unwrap() = Vec3::X;
        *after.get_mut(CHUNK_SIZE).unwrap() = Vec3::Y;
        let first = after.chunks[1].as_ptr();
        *after.get_mut(CHUNK_SIZE + 1).unwrap() = Vec3::Z;
        assert_eq!(first, after.chunks[1].as_ptr());
        for (i, chunk) in before.chunks.iter().enumerate() {
            assert_eq!(Arc::ptr_eq(chunk, &after.chunks[i]), i >= 2);
        }
        assert_eq!(before.get(CHUNK_SIZE), Some(&Vec3::ZERO));
        assert_eq!(after.get(CHUNK_SIZE), Some(&Vec3::Y));
        assert_eq!(after.get(2 * CHUNK_SIZE), Some(&Vec3::ZERO));
    }

    #[test]
    fn shorter_prefix_shares_whole_chunks_and_tracks_the_partial_tail() {
        let data = Chunked::from((0..CHUNK_SIZE * 3).collect::<Vec<_>>().as_slice());
        let mut coarse = data.prefix(CHUNK_SIZE + 13).unwrap();
        assert!(Arc::ptr_eq(&coarse.chunks[0], &data.chunks[0]));
        assert_eq!(coarse.iter().copied().last(), Some(CHUNK_SIZE + 12));
        assert_eq!(coarse.get(CHUNK_SIZE + 13), None);
        *coarse.get_mut(0).unwrap() = 4;
        assert_eq!(data.get(0), Some(&0));
        assert!(data.prefix(data.len() + 1).is_none());
        assert!(data.prefix(0).unwrap().is_empty());
    }

    #[test]
    fn empty_full_and_short_chunks_preserve_point_order() {
        for len in [0, 1, CHUNK_SIZE - 1, CHUNK_SIZE, CHUNK_SIZE + 1, CHUNK_SIZE * 2] {
            let values: Vec<_> = (0..len).collect();
            let array = Chunked::from(values.as_slice());
            assert_eq!(array.is_empty(), values.is_empty());
            assert_eq!(array.chunks().len(), len.div_ceil(CHUNK_SIZE));
            assert!(array.iter().eq(&values));
            assert_eq!(array.get(len), None);
            assert_eq!(Chunked::filled(len, 0).iter().count(), len);
        }
    }

    proptest! {
        #[test]
        fn edits_match_a_flat_array(len in 0..3 * CHUNK_SIZE,
            edits in prop::collection::vec((0..3 * CHUNK_SIZE, any::<u8>()), 0..100)) {
            let mut flat = vec![0; len];
            let mut array = Chunked::from(flat.as_slice());
            let saved = array.clone();
            for (index, value) in edits {
                prop_assert_eq!(array.get(index), flat.get(index));
                if let Some(slot) = array.get_mut(index) {
                    *slot = value;
                    flat[index] = value;
                }
            }
            prop_assert!(array.iter().eq(&flat));
            prop_assert!(saved.iter().all(|&v| v == 0));
        }
    }
}
