//! Bảng màu "Sáng thoáng".

/// Đổi qua lại giữa `0xRRGGBB` và cách viết màu của Windows.
pub const fn rgb(hex: u32) -> u32 {
    (hex & 0xFF) << 16 | hex & 0xFF00 | hex >> 16
}

/// Màu viết `0xRRGGBB`, trừ màu chữ.
pub struct Colors {
    pub back: u32,
    /// Dải dưới cùng.
    pub band: u32,
    pub text: u32,
    pub dim: u32,
    pub line: u32,
    /// Viền quanh cửa sổ.
    pub rim: u32,
    pub hover: u32,
    pub selected: u32,
    pub accent: u32,
    pub on_accent: u32,
}

pub const LIGHT: Colors = Colors {
    back: 0xFFFFFF,
    band: 0xF1F3F6,
    text: rgb(0x1C2024),
    dim: rgb(0x5C646E),
    line: 0xE1E5EA,
    rim: 0xAEB6C0,
    hover: 0xE6EBF1,
    selected: 0xDCE9F8,
    accent: 0x1763B6,
    on_accent: rgb(0xFFFFFF),
};
pub const DARK: Colors = Colors {
    back: 0x282C31,
    band: 0x1E2125,
    text: rgb(0xF1F3F5),
    dim: rgb(0xA9B1BB),
    line: 0x383D44,
    rim: 0x454B53,
    hover: 0x343A41,
    selected: 0x2B4562,
    accent: 0x6FB2F5,
    on_accent: rgb(0x0C1A28),
};
