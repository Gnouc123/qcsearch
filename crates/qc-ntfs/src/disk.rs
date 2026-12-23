//! Đọc ổ NTFS theo byte: thông số ổ và bảng file.

use std::io;

use crate::record::{ATTRIBUTE_LIST, DATA, Record, Sealed, listed_records, u16_at, u64_at, unseal};

/// Bản ghi mô tả chính bảng file.
const MFT: u32 = 0;

fn bad(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

pub trait ReadAt {
    /// Đọc đủ `buf`. `offset` và độ dài luôn là bội của cỡ cụm, trừ sector đầu tiên của ổ.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
}

pub trait RecordSource {
    /// Đọc một bản ghi của bảng file. `false` nếu bản ghi không được dùng.
    /// Bản ghi có thể còn hoặc đã bỏ số kiểm tra cuối sector.
    fn record(&self, number: u32, buf: &mut Vec<u8>) -> io::Result<bool>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Geometry {
    pub cluster: u64,
    pub record: usize,
    pub mft_lcn: u64,
    pub serial: u64,
}

impl Geometry {
    /// Đọc sector khởi động (ít nhất 512 byte).
    pub fn parse(boot: &[u8]) -> io::Result<Self> {
        if boot.len() < 512 || &boot[3..11] != b"NTFS    " {
            return Err(bad("không phải ổ NTFS"));
        }
        let field = |v: Option<u64>| v.ok_or_else(|| bad("sector khởi động hỏng"));
        let sector = field(u16_at(boot, 0x0B).map(u64::from))?;
        let per_cluster = match boot[0x0D] {
            n @ 0..=0x80 => u64::from(n),
            n => 1 << (256 - u32::from(n)).min(31),
        };
        let cluster = sector * per_cluster;
        let record = match boot[0x40] as i8 {
            n if n > 0 => cluster * n as u64,
            n => 1 << u32::from(n.unsigned_abs()).min(31),
        };
        let sizes_ok = sector.is_power_of_two()
            && (512..=4096).contains(&sector)
            && cluster.is_power_of_two()
            && cluster <= 2 << 20
            && record.is_power_of_two()
            && (512..=65536).contains(&record);
        if !sizes_ok {
            return Err(bad("thông số ổ NTFS không hợp lệ"));
        }
        let (mft_lcn, serial) = (field(u64_at(boot, 0x30))?, field(u64_at(boot, 0x48))?);
        Ok(Self { cluster, record: record as usize, mft_lcn, serial })
    }
}

/// Các đoạn của một file trên đĩa.
#[derive(Debug, Clone, Default)]
pub struct Extents {
    runs: Vec<(u64, u64)>,
}

impl Extents {
    fn clusters(&self) -> u64 {
        self.runs.iter().map(|r| r.1).fold(0, u64::saturating_add)
    }

    /// Đọc từ vị trí `offset` trong file. `offset` là bội của cỡ cụm.
    fn read(&self, disk: &impl ReadAt, cluster: u64, offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
        let mut skip = offset / cluster;
        for &(lcn, len) in &self.runs {
            if buf.is_empty() {
                break;
            }
            if skip >= len {
                skip -= len;
                continue;
            }
            let n = (len - skip).saturating_mul(cluster).min(buf.len() as u64) as usize;
            let (now, later) = buf.split_at_mut(n);
            let at = (lcn + skip).checked_mul(cluster).ok_or_else(|| bad("vị trí trên đĩa sai"))?;
            disk.read_at(at, now)?;
            buf = later;
            skip = 0;
        }
        if buf.is_empty() { Ok(()) } else { Err(bad("đọc quá cuối file")) }
    }
}

/// Đọc nội dung `$ATTRIBUTE_LIST`, dù nằm trong bản ghi hay ngoài đĩa.
pub(crate) fn attribute_list(disk: &impl ReadAt, geo: &Geometry, r: Record) -> io::Result<Option<Vec<u8>>> {
    // NTFS giới hạn danh sách này ở 256 KB.
    const MAX: u64 = 256 * 1024;
    let Some(a) = r.attributes().find(|a| a.kind == ATTRIBUTE_LIST) else { return Ok(None) };
    if let Some(v) = a.value() {
        return Ok(Some(v.to_vec()));
    }
    let (Some(runs), Some(size)) = (a.runs(), a.size().filter(|s| *s <= MAX)) else {
        return Err(bad("$ATTRIBUTE_LIST hỏng"));
    };
    let mut buf = vec![0; size.next_multiple_of(geo.cluster) as usize];
    Extents { runs }.read(disk, geo.cluster, 0, &mut buf)?;
    buf.truncate(size as usize);
    Ok(Some(buf))
}

/// Ổ đã xác định được vị trí của toàn bộ bảng file.
pub struct Disk<R> {
    pub from: R,
    pub geometry: Geometry,
    mft: Extents,
    records: u32,
}

impl<R: ReadAt> Disk<R> {
    pub fn open(from: R) -> io::Result<Self> {
        // Ổ có sector 4 KB chỉ cho đọc tròn sector.
        let mut boot = vec![0; 4096];
        from.read_at(0, &mut boot)?;
        let geometry = Geometry::parse(&boot)?;
        Self::with_geometry(from, geometry)
    }

    pub fn with_geometry(from: R, geometry: Geometry) -> io::Result<Self> {
        let cluster = geometry.cluster;
        // Đoạn đầu của bảng file luôn chứa bản ghi mô tả chính nó.
        let first = (geometry.record as u64).div_ceil(cluster);
        let start = Extents { runs: vec![(geometry.mft_lcn, first)] };
        let mut buf = vec![0; (first * cluster) as usize];
        start.read(&from, cluster, 0, &mut buf)?;
        buf.truncate(geometry.record);
        if unseal(&mut buf) != Sealed::Ok {
            return Err(bad("không đọc được bản ghi $MFT"));
        }
        let record = Record(&buf);
        let data = record.data().filter(|d| d.first_vcn() == 0).ok_or_else(|| bad("thiếu dữ liệu $MFT"))?;
        let (runs, size) = data.runs().zip(data.initialized()).ok_or_else(|| bad("dữ liệu $MFT hỏng"))?;
        let list = attribute_list(&from, &geometry, record)?;
        let mut disk = Self { from, geometry, mft: Extents { runs }, records: 0 };
        disk.records = disk.count(size);
        if let Some(list) = list {
            disk.add_far_extents(&list)?;
            disk.records = disk.count(size);
        }
        Ok(disk)
    }

    /// Số bản ghi nằm trong phần đã biết vị trí.
    fn count(&self, size: u64) -> u32 {
        let known = self.mft.clusters().saturating_mul(self.geometry.cluster);
        u32::try_from(size.min(known) / self.geometry.record as u64).unwrap_or(u32::MAX)
    }

    /// Bảng file phân mảnh nhiều: các đoạn sau được ghi trong bản ghi mở rộng, theo đúng thứ tự.
    fn add_far_extents(&mut self, list: &[u8]) -> io::Result<()> {
        let mut far: Vec<u32> =
            listed_records(list).into_iter().filter(|(kind, r)| *kind == DATA && *r != MFT).map(|(_, r)| r).collect();
        far.dedup();
        for number in far {
            // Đoạn mới có thể nằm sau nên phải mở rộng dần.
            self.records = self.count(u64::MAX);
            let mut buf = Vec::new();
            if !self.record(number, &mut buf)? || unseal(&mut buf) != Sealed::Ok {
                return Err(bad("thiếu một phần $MFT"));
            }
            let r = Record(&buf);
            let part =
                r.data().filter(|d| r.base().is_some_and(|b| b.record == MFT) && d.first_vcn() == self.mft.clusters());
            self.mft.runs.extend(part.and_then(|d| d.runs()).ok_or_else(|| bad("một phần $MFT bị hỏng"))?);
        }
        Ok(())
    }

    pub fn records(&self) -> u32 {
        self.records
    }

    /// Đọc lần lượt cả bảng file, gọi `each` với số bản ghi đầu tiên và các bản ghi trong mỗi khối.
    pub fn read_all(&self, mut each: impl FnMut(u32, &mut [u8]) -> io::Result<()>) -> io::Result<()> {
        const BLOCK: usize = 4 << 20;
        let size = self.geometry.record;
        let mut buf = vec![0; BLOCK.min(self.records as usize * size).next_multiple_of(self.geometry.cluster as usize)];
        let mut at = 0;
        while at < self.records {
            let n = ((self.records - at) as usize).min(BLOCK / size);
            let bytes = &mut buf[..(n * size).next_multiple_of(self.geometry.cluster as usize)];
            self.mft.read(&self.from, self.geometry.cluster, u64::from(at) * size as u64, bytes)?;
            each(at, &mut bytes[..n * size])?;
            at += n as u32;
        }
        Ok(())
    }
}

impl<R: ReadAt> ReadAt for Disk<R> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.from.read_at(offset, buf)
    }
}

impl<R: ReadAt> RecordSource for Disk<R> {
    fn record(&self, number: u32, buf: &mut Vec<u8>) -> io::Result<bool> {
        if number >= self.records {
            return Ok(false);
        }
        let (size, cluster) = (self.geometry.record, self.geometry.cluster as usize);
        let at = number as usize * size;
        let (start, within) = (at / cluster * cluster, at % cluster);
        buf.clear();
        buf.resize((within + size).next_multiple_of(cluster), 0);
        self.mft.read(&self.from, cluster as u64, start as u64, buf)?;
        buf.copy_within(within..within + size, 0);
        buf.truncate(size);
        Ok(buf.starts_with(b"FILE") && Record(buf).in_use())
    }
}

impl<T: ReadAt> ReadAt for &T {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        (**self).read_at(offset, buf)
    }
}
