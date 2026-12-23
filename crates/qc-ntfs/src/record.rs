//! Phân tích một bản ghi của bảng file. Dữ liệu trên đĩa có thể hỏng nên mọi vị trí đều được kiểm tra.

/// Số byte giữa hai chỗ kiểm tra trong bản ghi, không phụ thuộc cỡ sector.
const STRIDE: usize = 512;

pub fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// Mã file của NTFS: số bản ghi và số thứ tự (tăng mỗi lần bản ghi được dùng lại).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileRef {
    pub record: u32,
    pub seq: u16,
}

impl FileRef {
    /// `None` nếu số bản ghi vượt 32 bit; ổ thật không thể có nhiều file đến vậy.
    pub fn new(raw: u64) -> Option<Self> {
        Some(Self { record: u32::try_from(raw & 0xFFFF_FFFF_FFFF).ok()?, seq: (raw >> 48) as u16 })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Sealed {
    Ok,
    /// Không phải bản ghi file (vùng chưa dùng).
    Empty,
    /// Đọc trúng lúc Windows đang ghi, hoặc sector hỏng.
    Torn,
}

/// Trả lại hai byte cuối của mỗi sector mà NTFS đã thay bằng số kiểm tra.
pub fn unseal(b: &mut [u8]) -> Sealed {
    if b.get(..4) != Some(b"FILE") {
        return if b.get(..4) == Some(b"BAAD") { Sealed::Torn } else { Sealed::Empty };
    }
    let (Some(at), Some(count)) = (u16_at(b, 4), u16_at(b, 6)) else { return Sealed::Torn };
    let (at, sectors) = (usize::from(at), b.len() / STRIDE);
    if usize::from(count) != sectors + 1 || at + usize::from(count) * 2 > STRIDE - 2 {
        return Sealed::Torn;
    }
    let mark = [b[at], b[at + 1]];
    let ends = (1..=sectors).map(|s| s * STRIDE - 2);
    if ends.clone().any(|end| b[end..end + 2] != mark) {
        return Sealed::Torn;
    }
    for (i, end) in ends.enumerate() {
        b.copy_within(at + 2 + i * 2..at + 4 + i * 2, end);
    }
    Sealed::Ok
}

pub struct Attribute<'a> {
    pub kind: u32,
    named: bool,
    body: &'a [u8],
}

pub const STANDARD_INFORMATION: u32 = 0x10;
pub const ATTRIBUTE_LIST: u32 = 0x20;
pub const FILE_NAME: u32 = 0x30;
pub const DATA: u32 = 0x80;

impl<'a> Attribute<'a> {
    fn is_resident(&self) -> bool {
        self.body.get(8) == Some(&0)
    }

    /// Nội dung nằm ngay trong bản ghi.
    pub fn value(&self) -> Option<&'a [u8]> {
        if !self.is_resident() {
            return None;
        }
        let at = usize::from(u16_at(self.body, 0x14)?);
        self.body.get(at..at.checked_add(u32_at(self.body, 0x10)? as usize)?)
    }

    /// Vị trí cụm đầu tiên mà phần này mô tả. Khác 0 nếu là phần nối tiếp của một file phân mảnh.
    pub fn first_vcn(&self) -> u64 {
        if self.is_resident() { 0 } else { u64_at(self.body, 0x10).unwrap_or(0) }
    }

    pub fn size(&self) -> Option<u64> {
        if self.is_resident() { u32_at(self.body, 0x10).map(u64::from) } else { u64_at(self.body, 0x30) }
    }

    /// Dung lượng phần đã được ghi thật, dùng cho `$MFT`.
    pub fn initialized(&self) -> Option<u64> {
        u64_at(self.body, 0x38).filter(|_| !self.is_resident())
    }

    /// Các đoạn trên đĩa: (cụm đầu, số cụm). Đoạn rỗng (sparse) làm kết quả là `None`.
    pub fn runs(&self) -> Option<Vec<(u64, u64)>> {
        let mut at = usize::from(u16_at(self.body, 0x20).filter(|_| !self.is_resident())?);
        let mut out = Vec::new();
        let mut lcn = 0i64;
        loop {
            let head = *self.body.get(at)?;
            if head == 0 {
                return Some(out);
            }
            let (len_bytes, lcn_bytes) = (usize::from(head & 15), usize::from(head >> 4));
            if len_bytes == 0 || len_bytes > 8 || lcn_bytes == 0 || lcn_bytes > 8 {
                return None;
            }
            let number = |from: usize, n: usize, signed: bool| {
                let bytes = self.body.get(from..from + n)?;
                let fill = if signed && bytes[n - 1] >= 0x80 { 0xFF } else { 0 };
                let mut full = [fill; 8];
                full[..n].copy_from_slice(bytes);
                Some(i64::from_le_bytes(full))
            };
            let len = number(at + 1, len_bytes, false)?;
            lcn = lcn.checked_add(number(at + 1 + len_bytes, lcn_bytes, true)?)?;
            out.push((u64::try_from(lcn).ok()?, u64::try_from(len).ok().filter(|l| *l > 0)?));
            at += 1 + len_bytes + lcn_bytes;
        }
    }
}

/// Bản ghi đã qua [`unseal`].
#[derive(Clone, Copy)]
pub struct Record<'a>(pub &'a [u8]);

impl<'a> Record<'a> {
    fn flags(&self) -> u16 {
        u16_at(self.0, 0x16).unwrap_or(0)
    }

    pub fn in_use(&self) -> bool {
        self.flags() & 1 != 0
    }

    pub fn is_dir(&self) -> bool {
        self.flags() & 2 != 0
    }

    pub fn seq(&self) -> u16 {
        u16_at(self.0, 0x10).unwrap_or(0)
    }

    /// Bản ghi gốc, nếu đây là bản ghi mở rộng.
    pub fn base(&self) -> Option<FileRef> {
        u64_at(self.0, 0x20).filter(|r| *r != 0).and_then(FileRef::new)
    }

    pub fn attributes(&self) -> impl Iterator<Item = Attribute<'a>> + use<'a> {
        let b = self.0;
        let mut at = usize::from(u16_at(b, 0x14).unwrap_or(u16::MAX));
        std::iter::from_fn(move || {
            let kind = u32_at(b, at).filter(|k| *k != u32::MAX)?;
            let len = u32_at(b, at + 4)? as usize;
            let body = b.get(at..at.checked_add(len)?).filter(|b| b.len() >= 0x18)?;
            at += len;
            Some(Attribute { kind, named: body[9] != 0, body })
        })
    }

    /// Phần đầu của nội dung chính (không tính luồng phụ có tên).
    pub fn data(&self) -> Option<Attribute<'a>> {
        self.attributes().find(|a| a.kind == DATA && !a.named)
    }
}

/// Đổi FILETIME (100 nano giây từ năm 1601) sang giây từ 1970; ngoài khoảng thì lấy mức gần nhất.
pub fn unix_time(filetime: u64) -> u32 {
    (filetime / 10_000_000).saturating_sub(11_644_473_600).min(u64::from(u32::MAX)) as u32
}

/// Những gì một bản ghi cho biết về file.
#[derive(Default)]
pub struct Facts {
    pub mtime: Option<u32>,
    pub size: Option<u64>,
    /// Thư mục cha và tên (WTF-8). Mỗi hard link một mục.
    pub links: Vec<(FileRef, Vec<u8>)>,
}

impl Facts {
    /// Ghi thêm thông tin từ bản ghi. Bỏ tên 8.3 của DOS.
    pub fn read(&mut self, r: Record) {
        for a in r.attributes() {
            match a.kind {
                STANDARD_INFORMATION => {
                    self.mtime = a.value().and_then(|v| u64_at(v, 8)).map(unix_time).or(self.mtime);
                }
                FILE_NAME => self.links.extend(a.value().and_then(file_name)),
                DATA if !a.named && a.first_vcn() == 0 => self.size = a.size().or(self.size),
                _ => {}
            }
        }
    }
}

fn file_name(v: &[u8]) -> Option<(FileRef, Vec<u8>)> {
    const DOS: u8 = 2;
    if *v.get(0x41)? == DOS {
        return None;
    }
    let bytes = v.get(0x42..0x42 + usize::from(v[0x40]) * 2)?;
    let mut units = [0; 255];
    let units = &mut units[..bytes.len() / 2];
    for (u, b) in units.iter_mut().zip(bytes.chunks_exact(2)) {
        *u = u16::from_le_bytes([b[0], b[1]]);
    }
    Some((FileRef::new(u64_at(v, 0)?)?, qc_core::text::wtf8_from_utf16(units)))
}

/// Số các bản ghi được nêu trong `$ATTRIBUTE_LIST`, có thể lặp.
pub fn listed_records(list: &[u8]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let (Some(kind), Some(len), Some(r)) = (u32_at(list, at), u16_at(list, at + 4), u64_at(list, at + 0x10)) {
        if len < 0x18 {
            break;
        }
        out.extend(FileRef::new(r).map(|r| (kind, r.record)));
        at += usize::from(len);
    }
    out
}
