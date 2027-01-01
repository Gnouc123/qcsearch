//! Cửa sổ nào được có nút trên thanh.

/// Những điều Windows cho biết về một cửa sổ cấp cao nhất.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub visible: bool,
    /// Windows giấu đi dù vẫn báo là hiện: app Store đang ngủ, cửa sổ ở màn hình ảo khác.
    pub cloaked: bool,
    /// Có cửa sổ chủ, như hộp thoại.
    pub owned: bool,
    /// `WS_EX_APPWINDOW`: đòi có nút.
    pub app: bool,
    /// `WS_EX_TOOLWINDOW`: không muốn có nút.
    pub tool: bool,
    /// `WS_EX_NOACTIVATE`: không bao giờ nhận phím.
    pub no_activate: bool,
    /// Chương trình đã xin bỏ nút qua `ITaskbarList::DeleteTab`.
    pub removed: bool,
    pub width: i32,
    pub height: i32,
    pub class: String,
}

/// Lớp cửa sổ của chính Windows, không phải ứng dụng: menu Start, trung tâm thông báo, hình nền, và cửa sổ
/// thế chỗ của một app đang treo (app đó đã có nút rồi).
const SHELL: [&str; 7] = [
    "Windows.UI.Core.CoreWindow",
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "MultitaskingViewFrame",
    "Ghost",
];

pub fn has_button(f: &Facts) -> bool {
    f.visible
        && !f.cloaked
        && !f.removed
        && !f.tool_only()
        && (f.app || !f.owned && !f.no_activate)
        && f.width > 1
        && f.height > 1
        && !SHELL.contains(&f.class.as_str())
}

impl Facts {
    /// `WS_EX_APPWINDOW` thắng `WS_EX_TOOLWINDOW`.
    fn tool_only(&self) -> bool {
        self.tool && !self.app
    }
}
