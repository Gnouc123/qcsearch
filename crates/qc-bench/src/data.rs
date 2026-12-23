//! Sinh cây thư mục giả lập giống một ổ Windows. Cùng một hạt giống luôn cho cùng dữ liệu.

use qc_core::index::{EntryId, Index, IndexError, NewEntry};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() >> 32) as usize) % n
    }

    fn pick<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }
}

const VI: &[&str] = &[
    "Hóa đơn",
    "Hoá Đơn",
    "hoa don",
    "Báo cáo",
    "bao_cao",
    "Hợp đồng",
    "Biên bản",
    "Kế hoạch",
    "Danh sách",
    "Phiếu xuất kho",
    "Phiếu nhập",
    "Bảng lương",
    "Công văn",
    "Quyết định",
    "Đề nghị thanh toán",
    "Hồ sơ",
    "Tài liệu",
    "Ảnh cưới",
    "Bài tập",
    "Đơn xin nghỉ",
    "Sổ tay",
    "Quy trình",
    "Thông báo",
    "Giấy phép",
    "Dự toán",
    "Nghiệm thu",
    "Đối chiếu công nợ",
    "Lịch làm việc",
];
const VI_TAIL: &[&str] = &[
    "tháng",
    "quý",
    "năm",
    "khách hàng",
    "công ty",
    "bản cuối",
    "đã ký",
    "sửa lần",
    "Hà Nội",
    "Đà Nẵng",
    "Sài Gòn",
    "nhân sự",
    "kế toán",
    "kho",
    "số lô",
    "mẫu mới",
    "chị Hương",
    "anh Tuấn",
];
const EN: &[&str] = &[
    "Report",
    "Invoice",
    "Meeting Notes",
    "Budget",
    "Final",
    "Draft",
    "Presentation",
    "Contract",
    "Resume",
    "Manual",
    "Setup",
    "Backup",
    "Screenshot",
    "Project",
    "Export",
    "Data",
    "Summary",
    "Template",
    "Schedule",
    "Archive",
];
const CODE: &[&str] = &[
    "index",
    "package",
    "utils",
    "main",
    "config",
    "types",
    "helpers",
    "button",
    "readme",
    "license",
    "changelog",
    "server",
    "client",
    "parser",
    "format",
    "stream",
    "buffer",
    "router",
    "test",
    "constants",
    "errors",
    "worker",
    "shared",
    "module",
    "styles",
];
const CODE_EXT: &[&str] =
    &["js", "js", "js", "ts", "d.ts", "json", "map", "md", "css", "py", "h", "cpp", "html", "mjs"];
const SYS: &[&str] = &[
    "Windows", "Shell", "Audio", "Network", "Print", "Security", "Update", "Driver", "Input", "Graphics", "Kernel",
    "Device", "System", "Runtime", "Media", "Storage", "Crypto", "Remote", "Search", "Service",
];
const SYS_EXT: &[&str] =
    &["dll", "dll", "dll", "exe", "mui", "sys", "inf", "cat", "dat", "xml", "manifest", "pnf", "tlb"];
const DOC_EXT: &[&str] = &["pdf", "docx", "xlsx", "doc", "xls", "pptx", "txt", "PDF"];

#[derive(Clone, Copy)]
enum Area {
    System,
    Code,
    Personal,
    AppData,
}

fn file_name(r: &mut Rng, area: Area, out: &mut String) {
    use std::fmt::Write;
    out.clear();
    let w = |out: &mut String, args: std::fmt::Arguments| out.write_fmt(args).expect("ghi vào String không lỗi");
    match (area, r.below(10)) {
        (Area::System, 0..=2) => w(
            out,
            format_args!(
                "amd64_microsoft-windows-{}-{}_31bf3856ad364e35_10.0.{}.{}_none_{:016x}.manifest",
                r.pick(SYS).to_lowercase(),
                r.pick(SYS).to_lowercase(),
                19000 + r.below(4000),
                r.below(5000),
                r.next()
            ),
        ),
        (Area::System, _) => w(out, format_args!("{}{}{}.{}", r.pick(SYS), r.pick(SYS), r.below(400), r.pick(SYS_EXT))),
        (Area::Code, 0..=3) => w(out, format_args!("{}.{}", r.pick(CODE), r.pick(CODE_EXT))),
        (Area::Code, _) => {
            w(out, format_args!("{}-{}{}.{}", r.pick(CODE), r.pick(CODE), r.below(900), r.pick(CODE_EXT)))
        }
        (Area::Personal, 0..=4) => w(
            out,
            format_args!(
                "{} {} {:02}-{}.{}",
                r.pick(VI),
                r.pick(VI_TAIL),
                1 + r.below(12),
                2015 + r.below(12),
                r.pick(DOC_EXT)
            ),
        ),
        (Area::Personal, 5..=7) => w(
            out,
            format_args!(
                "IMG_{}{:02}{:02}_{:06}.{}",
                2015 + r.below(12),
                1 + r.below(12),
                1 + r.below(28),
                r.below(240_000),
                r.pick(&["jpg", "JPG", "HEIC", "mp4", "png"])
            ),
        ),
        (Area::Personal, _) => {
            w(out, format_args!("{} {} ({}).{}", r.pick(EN), r.pick(EN), r.below(300), r.pick(DOC_EXT)))
        }
        (Area::AppData, 0..=4) => w(out, format_args!("f_{:06x}", r.below(0xFF_FFFF))),
        (Area::AppData, 5..=7) => {
            w(out, format_args!("{:016x}{:016x}.{}", r.next(), r.next(), r.pick(&["tmp", "cache", "dat", "log"])))
        }
        (Area::AppData, _) => {
            w(out, format_args!("{}_{}.{}", r.pick(EN), r.below(10_000), r.pick(&["log", "json", "db", "ldb"])))
        }
    }
}

/// Chỉ mục có đúng `count` mục, gồm khoảng 12% thư mục.
pub fn build(count: usize, seed: u64) -> Result<Index, IndexError> {
    let mut r = Rng::new(seed);
    let mut ix = Index::new();
    let dir = |ix: &mut Index, parent: EntryId, name: &str| {
        ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir: true, size: 0, mtime: 1_600_000_000 })
    };
    let c = ix.add_root("C:")?;
    let d = ix.add_root("D:")?;
    let windows = dir(&mut ix, c, "Windows")?;
    let users = dir(&mut ix, c, "Users")?;
    let me = dir(&mut ix, users, "An")?;
    let app_data = dir(&mut ix, me, "AppData")?;
    let work = dir(&mut ix, d, "Công việc")?;
    let source = dir(&mut ix, d, "source")?;
    let modules = dir(&mut ix, source, "node_modules")?;
    let sxs = dir(&mut ix, windows, "WinSxS")?;
    let mut dirs = vec![
        (sxs, Area::System),
        (windows, Area::System),
        (source, Area::Code),
        (modules, Area::Code),
        (work, Area::Personal),
        (me, Area::Personal),
        (app_data, Area::AppData),
    ];
    let mut name = String::new();
    while ix.len() < count {
        // Thư mục mới hơn được chọn nhiều hơn, để cây có độ sâu như thật.
        let n = dirs.len();
        let pick = if r.below(2) == 0 { r.below(n) } else { n - 1 - r.below(n.min(2000)) };
        let (parent, area) = dirs[pick];
        file_name(&mut r, area, &mut name);
        let is_dir = r.below(100) < 12;
        if is_dir && let Some(dot) = name.rfind('.') {
            name.truncate(dot);
        }
        let size = if r.below(20_000) == 0 { 5 << 30 } else { 1 << r.below(26) };
        let id = ix.add(NewEntry {
            parent: Some(parent),
            name: name.as_bytes(),
            is_dir,
            size: if is_dir { 0 } else { size + r.below(1000) as u64 },
            mtime: 1_420_000_000 + r.below(376_000_000) as u32,
        })?;
        if is_dir {
            dirs.push((id, area));
        }
    }
    ix.finish();
    Ok(ix)
}
