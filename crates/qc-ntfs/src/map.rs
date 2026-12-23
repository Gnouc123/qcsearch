//! Bảng đổi mã file NTFS sang vị trí trong chỉ mục.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};

use qc_core::index::{EntryId, Index};
use qc_core::store::{Loader, Saver, corrupt};

use crate::record::FileRef;

const NONE: u32 = u32::MAX;

#[derive(Default)]
pub struct FileMap {
    /// Theo số bản ghi: mục đầu tiên của file.
    first: Vec<EntryId>,
    seqs: Vec<u16>,
    /// Các hard link còn lại: (số bản ghi, mục).
    more: BTreeSet<(u32, EntryId)>,
}

impl FileMap {
    pub fn with_records(count: u32) -> Self {
        Self { first: vec![NONE; count as usize], seqs: vec![0; count as usize], more: BTreeSet::new() }
    }

    pub fn records(&self) -> u32 {
        self.first.len() as u32
    }

    pub fn seq(&self, record: u32) -> Option<u16> {
        self.first(record).map(|_| self.seqs[record as usize])
    }

    fn first(&self, record: u32) -> Option<EntryId> {
        self.first.get(record as usize).copied().filter(|e| *e != NONE)
    }

    /// Mục của đúng file này; `None` nếu bản ghi đã được dùng cho file khác.
    pub fn get(&self, file: FileRef) -> Option<EntryId> {
        self.first(file.record).filter(|_| self.seqs[file.record as usize] == file.seq)
    }

    pub fn entries(&self, record: u32) -> Vec<EntryId> {
        let more = self.more.range((record, 0)..=(record, u32::MAX)).map(|m| m.1);
        self.first(record).into_iter().chain(more).collect()
    }

    pub fn add(&mut self, file: FileRef, id: EntryId) {
        let i = file.record as usize;
        if i >= self.first.len() {
            let grow = (i + 1 - self.first.len()).max(1024);
            self.first.reserve_exact(grow);
            self.seqs.reserve_exact(grow);
            self.first.resize(i + 1, NONE);
            self.seqs.resize(i + 1, 0);
        }
        if self.first[i] == NONE {
            self.first[i] = id;
            self.seqs[i] = file.seq;
        } else {
            self.more.insert((file.record, id));
        }
    }

    pub fn remove(&mut self, record: u32, id: EntryId) {
        if self.first(record) == Some(id) {
            let next = self.more.range((record, 0)..=(record, u32::MAX)).next().copied();
            self.first[record as usize] = next.map_or(NONE, |n| n.1);
            if let Some(n) = next {
                self.more.remove(&n);
            }
        } else {
            self.more.remove(&(record, id));
        }
    }

    pub fn save<W: Write>(&self, out: &mut Saver<W>) -> io::Result<()> {
        out.array(&self.first)?;
        out.array(&self.seqs)?;
        let (records, ids): (Vec<u32>, Vec<u32>) = self.more.iter().copied().unzip();
        out.array(&records)?;
        out.array(&ids)
    }

    pub fn load<R: Read>(from: &mut Loader<R>, index: &Index) -> io::Result<Self> {
        let (first, seqs): (Vec<u32>, Vec<u16>) = (from.array()?, from.array()?);
        let (records, ids): (Vec<u32>, Vec<u32>) = (from.array()?, from.array()?);
        let dangling = first.iter().filter(|e| **e != NONE).chain(&ids).any(|e| !index.contains(*e));
        if first.len() != seqs.len() || records.len() != ids.len() || dangling {
            return Err(corrupt("bảng mã file sai"));
        }
        Ok(Self { first, seqs, more: records.into_iter().zip(ids).collect() })
    }

    pub fn heap_bytes(&self) -> usize {
        self.first.capacity() * 4 + self.seqs.capacity() * 2 + self.more.len() * 12
    }
}
