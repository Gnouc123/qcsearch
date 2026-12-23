//! Ổ NTFS giả trong bộ nhớ: đủ để thử quét, theo dõi thay đổi và khôi phục.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io;

use qc_core::engine::SearchEngine;
use qc_ntfs::disk::{Geometry, ReadAt, RecordSource};
use qc_ntfs::live::{JournalInfo, JournalRead, LiveVolume, VolumeIndex};
use qc_ntfs::usn::reason;

pub const CLUSTER: usize = 4096;
pub const RECORD: usize = 1024;
const PER_CLUSTER: usize = CLUSTER / RECORD;
/// Bảng file nằm ở hai chỗ cách nhau, như ổ dùng lâu.
const FIRST_LCN: usize = 4;
const FIRST_LEN: usize = 6;
const SECOND_LCN: usize = 20;

pub const WIN32: u8 = 1;
pub const DOS: u8 = 2;

#[derive(Clone, Default)]
pub struct Rec {
    pub seq: u16,
    pub deleted: bool,
    pub is_dir: bool,
    /// Bản ghi gốc, nếu đây là bản ghi mở rộng.
    pub base: Option<(u32, u16)>,
    pub links: Vec<(u32, u8, String)>,
    pub size: Option<u64>,
    pub mtime: u32,
    /// Bản ghi mở rộng được nêu trong `$ATTRIBUTE_LIST`.
    pub list: Vec<u32>,
    pub torn: bool,
}

pub fn file(parent: u32, name: &str, size: u64, mtime: u32) -> Rec {
    Rec { seq: 1, links: vec![(parent, WIN32, name.into())], size: Some(size), mtime, ..Rec::default() }
}

pub fn dir(parent: u32, name: &str) -> Rec {
    Rec { is_dir: true, size: None, ..file(parent, name, 0, 7) }
}

#[derive(Clone)]
pub struct Fake {
    pub records: BTreeMap<u32, Rec>,
    /// Bản trên đĩa thật; `None` nghĩa là đĩa luôn khớp `records`.
    pub on_disk: Option<Vec<u8>>,
    pub journal: RefCell<Vec<(i64, u64, u32, i64)>>,
    pub journal_id: u64,
    pub first_usn: i64,
    pub now: i64,
    pub reads: Cell<usize>,
    pub geometry: Geometry,
    boot: Vec<u8>,
}

fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}

fn resident(kind: u32, value: &[u8]) -> Vec<u8> {
    let len = (24 + value.len()).next_multiple_of(8);
    let mut a = vec![0; len];
    put(&mut a, 0, &kind.to_le_bytes());
    put(&mut a, 4, &(len as u32).to_le_bytes());
    put(&mut a, 0x10, &(value.len() as u32).to_le_bytes());
    put(&mut a, 0x14, &24u16.to_le_bytes());
    put(&mut a, 24, value);
    a
}

fn non_resident(size: u64, runs: &[u8]) -> Vec<u8> {
    let len = (64 + runs.len() + 1).next_multiple_of(8);
    let mut a = vec![0; len];
    put(&mut a, 0, &0x80u32.to_le_bytes());
    put(&mut a, 4, &(len as u32).to_le_bytes());
    a[8] = 1;
    put(&mut a, 0x20, &64u16.to_le_bytes());
    for at in [0x28, 0x30, 0x38] {
        put(&mut a, at, &size.to_le_bytes());
    }
    put(&mut a, 64, runs);
    a
}

pub fn filetime(unix: u32) -> u64 {
    (u64::from(unix) + 11_644_473_600) * 10_000_000
}

impl Fake {
    pub fn new() -> Self {
        let mut boot = vec![0; 512];
        put(&mut boot, 3, b"NTFS    ");
        put(&mut boot, 0x0B, &512u16.to_le_bytes());
        boot[0x0D] = 8;
        put(&mut boot, 0x28, &100_000u64.to_le_bytes());
        put(&mut boot, 0x30, &(FIRST_LCN as u64).to_le_bytes());
        boot[0x40] = 0xF6; // 2^10
        put(&mut boot, 0x48, &0xABCD_1234u64.to_le_bytes());
        let geometry = Geometry::parse(&boot).unwrap();
        let mut root = dir(5, ".");
        root.seq = 5;
        Self {
            records: BTreeMap::from([(5, root), (11, Rec { seq: 11, ..dir(5, "$Extend") })]),
            on_disk: None,
            journal: RefCell::default(),
            journal_id: 77,
            first_usn: 0,
            now: filetime(1_796_000_000) as i64,
            reads: Cell::new(0),
            geometry,
            boot,
        }
    }

    fn parent_ref(&self, n: u32) -> u64 {
        let seq = self.records.get(&n).map_or(1, |r| r.seq);
        u64::from(n) | u64::from(seq) << 48
    }

    /// Bản ghi như Windows trả về: chưa thay hai byte cuối mỗi sector.
    pub fn raw(&self, n: u32) -> Vec<u8> {
        let mut b = vec![0; RECORD];
        let Some(r) = self.records.get(&n) else { return b };
        put(&mut b, 0, b"FILE");
        put(&mut b, 4, &0x30u16.to_le_bytes());
        put(&mut b, 6, &3u16.to_le_bytes());
        put(&mut b, 0x10, &r.seq.to_le_bytes());
        put(&mut b, 0x14, &0x38u16.to_le_bytes());
        put(&mut b, 0x16, &(u16::from(!r.deleted) | u16::from(r.is_dir) << 1).to_le_bytes());
        if let Some((n, seq)) = r.base {
            put(&mut b, 0x20, &(u64::from(n) | u64::from(seq) << 48).to_le_bytes());
        }
        let mut attrs = Vec::new();
        if r.base.is_none() {
            let mut si = vec![0; 48];
            put(&mut si, 8, &filetime(r.mtime).to_le_bytes());
            attrs.push(resident(0x10, &si));
        }
        if !r.list.is_empty() {
            let mut list = Vec::new();
            for ext in std::iter::once(&n).chain(&r.list) {
                let mut e = vec![0; 32];
                put(&mut e, 0, &0x30u32.to_le_bytes());
                put(&mut e, 4, &32u16.to_le_bytes());
                put(&mut e, 0x10, &self.parent_ref(*ext).to_le_bytes());
                list.extend(e);
            }
            attrs.push(resident(0x20, &list));
        }
        for (parent, namespace, name) in &r.links {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut v = vec![0; 0x42];
            put(&mut v, 0, &self.parent_ref(*parent).to_le_bytes());
            // Dung lượng cũ trong $FILE_NAME phải bị bỏ qua.
            put(&mut v, 0x30, &999_999u64.to_le_bytes());
            v[0x40] = (units.len() / 2) as u8;
            v[0x41] = *namespace;
            v.extend(units);
            attrs.push(resident(0x30, &v));
        }
        match r.size {
            Some(s) if s < 16 => attrs.push(resident(0x80, &vec![1; s as usize])),
            Some(s) => attrs.push(non_resident(s, &[0x11, 1, 100, 0])),
            None => {}
        }
        let mut at = 0x38;
        for a in attrs {
            put(&mut b, at, &a);
            at += a.len();
        }
        put(&mut b, at, &u32::MAX.to_le_bytes());
        put(&mut b, 0x18, &(at as u32 + 8).to_le_bytes());
        b
    }

    /// Bản ghi như trên đĩa: hai byte cuối mỗi sector được thay bằng số kiểm tra.
    fn sealed(mut b: Vec<u8>, torn: bool) -> Vec<u8> {
        if &b[..4] == b"FILE" {
            put(&mut b, 0x30, &0x0042u16.to_le_bytes());
            for s in 0..2 {
                let end = (s + 1) * 512 - 2;
                let real = [b[end], b[end + 1]];
                put(&mut b, 0x32 + s * 2, &real);
                put(&mut b, end, &0x0042u16.to_le_bytes());
            }
            if torn {
                b[1022] ^= 0xFF;
            }
        }
        b
    }

    pub fn image(&self) -> Vec<u8> {
        let count = self.records.keys().next_back().map_or(0, |n| *n as usize + 1).max(24);
        let clusters = count.div_ceil(PER_CLUSTER).max(FIRST_LEN + 1);
        let mut img = vec![0; (SECOND_LCN + clusters) * CLUSTER];
        put(&mut img, 0, &self.boot);
        for n in 0..clusters * PER_CLUSTER {
            let lcn = match n / PER_CLUSTER {
                c if c < FIRST_LEN => FIRST_LCN + c,
                c => SECOND_LCN + c - FIRST_LEN,
            };
            let raw = if n == 0 {
                let mut mft = Fake { records: BTreeMap::new(), ..self.clone() };
                mft.records.insert(0, Rec { size: None, ..file(5, "$MFT", 0, 0) });
                let mut b = mft.raw(0);
                let at = u32::from_le_bytes(b[0x18..0x1C].try_into().unwrap()) as usize - 8;
                let second = clusters - FIRST_LEN;
                let mut runs = vec![0x11, FIRST_LEN as u8, FIRST_LCN as u8, 0x12];
                runs.extend((second as u16).to_le_bytes());
                runs.push((SECOND_LCN - FIRST_LCN) as u8);
                let a = non_resident((clusters * CLUSTER) as u64, &runs);
                put(&mut b, at, &a);
                put(&mut b, at + a.len(), &u32::MAX.to_le_bytes());
                b
            } else {
                self.raw(n as u32)
            };
            let torn = self.records.get(&(n as u32)).is_some_and(|r| r.torn);
            put(&mut img, lcn * CLUSTER + n % PER_CLUSTER * RECORD, &Self::sealed(raw, torn));
        }
        img
    }

    pub fn log(&self, n: u32, why: u32) {
        let mut j = self.journal.borrow_mut();
        let usn = j.last().map_or(64, |r| r.0 + 80);
        j.push((usn, self.parent_ref(n), why, self.now));
    }

    pub fn create(&mut self, n: u32, rec: Rec) {
        self.records.insert(n, rec);
        self.log(n, reason::FILE_CREATE);
        self.log(n, reason::FILE_CREATE | reason::CLOSE);
    }

    pub fn delete(&mut self, n: u32) {
        self.log(n, reason::FILE_DELETE | reason::CLOSE);
        let r = self.records.get_mut(&n).unwrap();
        r.deleted = true;
        r.seq += 1;
    }

    pub fn relink(&mut self, n: u32, parent: u32, name: &str) {
        self.log(n, reason::RENAME_OLD_NAME);
        self.records.get_mut(&n).unwrap().links = vec![(parent, WIN32, name.into())];
        self.log(n, reason::RENAME_NEW_NAME);
        self.log(n, reason::RENAME_NEW_NAME | reason::CLOSE);
    }
}

pub struct Image(pub Vec<u8>);

impl ReadAt for Image {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let from = usize::try_from(offset).ok().and_then(|o| self.0.get(o..o.checked_add(buf.len())?));
        buf.copy_from_slice(from.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }
}

impl ReadAt for Fake {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.reads.set(self.reads.get() + 1);
        Image(self.on_disk.clone().unwrap_or_else(|| self.image())).read_at(offset, buf)
    }
}

impl RecordSource for Fake {
    fn record(&self, number: u32, buf: &mut Vec<u8>) -> io::Result<bool> {
        *buf = self.raw(number);
        Ok(self.records.get(&number).is_some_and(|r| !r.deleted))
    }
}

impl LiveVolume for Fake {
    fn geometry(&self) -> &Geometry {
        &self.geometry
    }

    fn journal(&self) -> io::Result<JournalInfo> {
        let next = self.journal.borrow().last().map_or(64, |r| r.0 + 80);
        Ok(JournalInfo { id: self.journal_id, first: self.first_usn, next })
    }

    fn read_journal(&self, id: u64, from: i64, wait: bool, buf: &mut Vec<u8>) -> io::Result<JournalRead> {
        if id != self.journal_id || (from != 0 && from < self.first_usn) {
            return Ok(JournalRead::Lost);
        }
        let j = self.journal.borrow();
        let page: Vec<_> = j.iter().filter(|r| r.0 >= from.max(self.first_usn)).take(7).copied().collect();
        if page.is_empty() && wait {
            return Ok(JournalRead::Stopped);
        }
        let next = page.last().map_or(from, |r| r.0 + 80);
        *buf = next.to_le_bytes().to_vec();
        for (usn, frn, why, time) in page {
            buf.extend(usn_record(frn, usn, time, why));
        }
        Ok(JournalRead::Data)
    }

    fn now(&self) -> i64 {
        self.now
    }
}

pub fn usn_record(frn: u64, usn: i64, time: i64, why: u32) -> Vec<u8> {
    let mut r = vec![0; 80];
    put(&mut r, 0, &80u32.to_le_bytes());
    put(&mut r, 4, &2u16.to_le_bytes());
    put(&mut r, 8, &frn.to_le_bytes());
    put(&mut r, 0x18, &usn.to_le_bytes());
    put(&mut r, 0x20, &time.to_le_bytes());
    put(&mut r, 0x28, &why.to_le_bytes());
    r
}

/// Mọi mục, dạng `đường dẫn|dung lượng|ngày`, đã sắp xếp.
pub fn listing(v: &VolumeIndex) -> Vec<String> {
    let mut out: Vec<String> = v
        .index()
        .ids()
        .map(|id| match v.engine.info(id) {
            Some(i) => format!("{}|{}|{}", String::from_utf8(i.path).unwrap(), i.size, i.mtime),
            None => format!("MẤT CHA {id}"),
        })
        .collect();
    out.sort();
    out
}
