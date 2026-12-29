//! Bấm phím và quan sát cửa sổ từ bên ngoài.
#![allow(dead_code, unsafe_code)]

use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use qc_service::security::wide;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Bài thử hỏng thì cửa sổ và dịch vụ giả vẫn chạy mãi; phải dừng hẳn tiến trình.
pub fn exit_on_panic() {
    let show = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        show(info);
        std::process::exit(101);
    }));
}

fn send(inputs: &[INPUT]) {
    // SAFETY: mảng sống hết lời gọi, cỡ phần tử đúng kiểu.
    let n = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    assert_eq!(n as usize, inputs.len(), "Windows không nhận phím");
}

fn key(vk: u16, scan: u16, flags: u32) -> INPUT {
    let ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

/// Giữ lần lượt các phím rồi nhả theo thứ tự ngược lại.
pub fn press(keys: &[u16]) {
    let down = keys.iter().map(|k| key(*k, 0, 0));
    let up = keys.iter().rev().map(|k| key(*k, 0, KEYEVENTF_KEYUP));
    send(&down.chain(up).collect::<Vec<_>>());
}

/// Gửi chữ như các bộ gõ tiếng Việt.
pub fn write(text: &str) {
    let inputs: Vec<_> = text
        .encode_utf16()
        .flat_map(|u| [key(0, u, KEYEVENTF_UNICODE), key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)])
        .collect();
    send(&inputs);
}

pub struct Window(HWND);

impl Window {
    pub fn find(class: &str) -> Self {
        let mut found = null_mut();
        // SAFETY: tên lớp kết thúc bằng 0.
        let ok = eventually(|| {
            found = unsafe { FindWindowW(wide(class).as_ptr(), null()) };
            !found.is_null()
        });
        assert!(ok, "không thấy cửa sổ");
        Self(found)
    }

    /// Cửa sổ đã lộ ra: nó nhận phím trước rồi mới lộ ra.
    pub fn wait_shown(&self) {
        let mut r = RECT::default();
        // SAFETY: `r` là nơi nhận.
        assert!(eventually(|| unsafe { GetWindowRgnBox(self.0, &mut r) } > NULLREGION), "cửa sổ không lộ ra");
    }

    pub fn is_visible(&self) -> bool {
        // SAFETY: handle sai cũng chỉ trả về 0.
        unsafe { IsWindowVisible(self.0) != 0 }
    }

    fn rect(&self) -> RECT {
        let mut r = RECT::default();
        // SAFETY: `r` là nơi nhận.
        unsafe { GetWindowRect(self.0, &mut r) };
        r
    }

    pub fn height(&self) -> i32 {
        let r = self.rect();
        r.bottom - r.top
    }

    pub fn eventually(&self, f: impl FnMut() -> bool) -> bool {
        eventually(f)
    }

    pub fn wait_visible(&self, visible: bool) {
        assert!(eventually(|| self.is_visible() == visible), "chờ cửa sổ {}", if visible { "hiện" } else { "ẩn" });
    }

    pub fn wait_height(&self, want: impl Fn(i32) -> bool) {
        assert!(eventually(|| want(self.height())), "chiều cao {}", self.height());
    }

    fn edit(&self) -> HWND {
        // SAFETY: tên lớp kết thúc bằng 0.
        unsafe { FindWindowExW(self.0, null_mut(), wide("EDIT").as_ptr(), null()) }
    }

    pub fn has_focus(&self) -> bool {
        // SAFETY: `info` là nơi nhận và đã khai đúng cỡ.
        unsafe {
            let thread = GetWindowThreadProcessId(self.0, null_mut());
            let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            GetGUIThreadInfo(thread, &mut info) != 0 && info.hwndFocus == self.edit() && GetForegroundWindow() == self.0
        }
    }

    pub fn wait_focus(&self) {
        assert!(eventually(|| self.has_focus()), "ô nhập không nhận được phím");
    }

    pub fn text(&self) -> String {
        let mut buf = [0u16; 512];
        // SAFETY: bộ đệm đủ dài như đã báo.
        let n = unsafe { SendMessageW(self.edit(), WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize) };
        String::from_utf16_lossy(&buf[..n as usize])
    }

    pub fn quit(&self) {
        self.tell(qc_ui::app::QUIT);
    }

    /// Gửi tin nhắn có tên `name`.
    pub fn tell(&self, name: &str) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.0, RegisterWindowMessageW(wide(name).as_ptr()), 0, 0) };
    }

    /// Gửi tin nhắn không mang con trỏ.
    pub fn post(&self, message: u32, w: usize) {
        // SAFETY: như trên.
        unsafe { PostMessageW(self.0, message, w, 0) };
    }

    /// Chờ cửa sổ làm xong mọi việc đang làm, kể cả vẽ.
    pub fn settle(&self) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { SendMessageW(self.0, WM_NULL, 0, 0) };
    }

    pub fn exists(&self) -> bool {
        // SAFETY: handle sai cũng chỉ trả về 0.
        unsafe { IsWindow(self.0) != 0 }
    }

    /// Ô có mã `id` trong hộp thoại. Ô có thể được tạo lại nên luôn tìm lại.
    pub fn item(&self, id: i32) -> Option<HWND> {
        // SAFETY: handle sai cũng chỉ trả về rỗng.
        let item = unsafe { GetDlgItem(self.0, id) };
        (!item.is_null()).then_some(item)
    }

    pub fn item_text(&self, id: i32) -> String {
        let mut buf = [0u16; 512];
        let item = self.item(id).expect("không có ô này");
        // SAFETY: bộ đệm đủ dài như đã báo.
        let n = unsafe { SendMessageW(item, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize) };
        String::from_utf16_lossy(&buf[..n as usize])
    }

    /// Bấm nút hoặc ô đánh dấu, không chờ nó làm xong (nút có thể mở hộp thoại khác).
    pub fn click(&self, id: i32) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.item(id).expect("không có ô này"), BM_CLICK, 0, 0) };
    }

    /// Bấm chuột trái ở điểm này của cửa sổ.
    pub fn click_at(&self, x: isize, y: isize) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.0, WM_LBUTTONUP, 0, y << 16 | x) };
    }

    /// Bấm chuột phải ở điểm này của cửa sổ, chờ menu hiện ra.
    pub fn right_click_at(&self, x: isize, y: isize) -> Self {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.0, WM_RBUTTONUP, 0, y << 16 | x) };
        let menu = Self::find("#32768");
        menu.wait_visible(true);
        menu
    }

    pub fn choose(&self, id: i32, index: usize) {
        // SAFETY: như trên.
        unsafe { SendMessageW(self.item(id).expect("không có ô này"), CB_SETCURSEL, index, 0) };
    }

    pub fn list(&self, id: i32) -> Vec<String> {
        let item = self.item(id).expect("không có ô này");
        // SAFETY: đường dẫn trong bài thử ngắn hơn bộ đệm.
        unsafe {
            let count = SendMessageW(item, LB_GETCOUNT, 0, 0);
            let text = |i| {
                let mut buf = [0u16; 512];
                let n = SendMessageW(item, LB_GETTEXT, i, buf.as_mut_ptr() as isize);
                String::from_utf16_lossy(&buf[..n as usize])
            };
            (0..count as usize).map(text).collect()
        }
    }

    /// Hai ô con đầu tiên đè lên nhau, nếu có.
    pub fn overlap(&self) -> Option<(RECT, RECT)> {
        let mut areas = Vec::new();
        // SAFETY: handle sai cũng chỉ trả về rỗng; `r` là nơi nhận.
        unsafe {
            let mut child = GetWindow(self.0, GW_CHILD);
            while !child.is_null() {
                let mut r = RECT::default();
                GetWindowRect(child, &mut r);
                areas.push(r);
                child = GetWindow(child, GW_HWNDNEXT);
            }
        }
        let meet = |a: &RECT, b: &RECT| a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
        areas.iter().enumerate().find_map(|(i, a)| Some((*a, *areas[i + 1..].iter().find(|b| meet(a, b))?)))
    }

    pub fn is_checked(&self, id: i32) -> bool {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { SendMessageW(self.item(id).expect("không có ô này"), BM_GETCHECK, 0, 0) == 1 }
    }

    /// Đưa hộp thoại lên trước để nhận phím.
    pub fn focus(&self) {
        // SAFETY: handle sai cũng chỉ trả về 0.
        assert!(eventually(|| unsafe {
            SetForegroundWindow(self.0);
            GetForegroundWindow() == self.0
        }));
    }

    /// Hộp thoại cửa sổ này đang mở và chờ.
    pub fn popup(&self) -> Self {
        let mut found = null_mut();
        let ok = eventually(|| {
            // SAFETY: handle sai cũng chỉ trả về rỗng.
            found = unsafe { GetLastActivePopup(self.0) };
            !found.is_null() && found != self.0
        });
        assert!(ok, "không thấy hộp thoại");
        Self(found)
    }

    /// Chọn sẵn `path` trong hộp chọn thư mục của Windows.
    pub fn browse_to(&self, path: &str) {
        const BFFM_SETSELECTIONW: u32 = WM_USER + 103;
        // SAFETY: hộp thoại ở cùng tiến trình nên đọc được chuỗi; chuỗi sống đến khi SendMessage xong.
        unsafe { SendMessageW(self.0, BFFM_SETSELECTIONW, 1, wide(path).as_ptr() as isize) };
    }
}

fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    f()
}

/// Chụp vùng màn hình của cửa sổ vào thư mục `QC_PICTURES`, nếu có đặt.
pub fn save_picture(w: &Window, name: &str) {
    let Ok(folder) = std::env::var("QC_PICTURES") else { return };
    std::thread::sleep(Duration::from_millis(400));
    let r = w.rect();
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    // SAFETY: các handle được tạo và trả lại trong khối này; bộ đệm đúng cỡ của ảnh 32 bit.
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(memory, bitmap);
        BitBlt(memory, 0, 0, width, height, screen, r.left, r.top, SRCCOPY);
        SelectObject(memory, old);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (width, height);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        GetDIBits(memory, bitmap, 0, height as u32, pixels.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS);
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
    }
    let mut file = b"BM".to_vec();
    file.extend((54 + pixels.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    for n in [54, 40, width as u32, height as u32, 32 << 16 | 1, 0, pixels.len() as u32, 0, 0, 0, 0] {
        file.extend(n.to_le_bytes());
    }
    file.extend(pixels);
    std::fs::write(std::path::Path::new(&folder).join(format!("{name}.bmp")), file).unwrap();
}

/// Chữ đang có trong bộ nhớ tạm, trống nếu không đọc được.
pub fn clipboard() -> String {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: vùng nhớ của bộ nhớ tạm là chuỗi kết thúc bằng 0, chỉ đọc khi bộ nhớ tạm đang mở.
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return String::new();
        }
        let mut text = Vec::new();
        let memory = GetClipboardData(CF_UNICODETEXT);
        let mut at = if memory.is_null() { null() } else { GlobalLock(memory).cast_const().cast::<u16>() };
        if !at.is_null() {
            while *at != 0 {
                text.push(*at);
                at = at.add(1);
            }
            GlobalUnlock(memory);
        }
        CloseClipboard();
        String::from_utf16_lossy(&text)
    }
}
