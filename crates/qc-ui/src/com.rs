//! Dùng đối tượng COM của Windows. `windows-sys` không khai báo các bảng hàm nên phải tự khai.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::ILFree;
use windows_sys::core::{GUID, HRESULT};

type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;

/// Ba hàm đầu của mọi bảng hàm, đúng thứ tự trong `unknwn.h`.
#[repr(C)]
pub struct Unknown {
    query: Query,
    add_ref: Count,
    release: Count,
}

/// Một con trỏ COM, tự trả lại khi xong.
pub struct Object(*mut c_void);

impl Object {
    /// Nhận con trỏ mà một hàm Windows vừa trả về cùng mã `code`.
    pub fn take(code: HRESULT, pointer: *mut c_void) -> io::Result<Self> {
        check(code)?;
        if pointer.is_null() { Err(io::ErrorKind::Unsupported.into()) } else { Ok(Self(pointer)) }
    }

    pub fn raw(&self) -> *mut c_void {
        self.0
    }

    /// # Safety
    /// `T` phải là bảng hàm của đúng giao diện mà con trỏ này đã được hỏi.
    pub unsafe fn table<T>(&self) -> &T {
        // SAFETY: đối tượng COM bắt đầu bằng con trỏ tới bảng hàm, sống ít nhất bằng đối tượng.
        unsafe { &**self.0.cast::<*const T>() }
    }

    pub fn cast(&self, id: &GUID) -> io::Result<Self> {
        let mut out = null_mut();
        // SAFETY: ba hàm đầu có ở mọi đối tượng; `out` là nơi nhận.
        let code = unsafe { (self.table::<Unknown>().query)(self.0, id, &mut out) };
        Self::take(code, out)
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: mỗi `Object` giữ đúng một lượt đếm.
        unsafe { (self.table::<Unknown>().release)(self.0) };
    }
}

pub fn check(code: HRESULT) -> io::Result<()> {
    if code < 0 { Err(io::Error::from_raw_os_error(code)) } else { Ok(()) }
}

/// Trong lúc còn sống, luồng này dùng được COM.
pub struct Com(PhantomData<*mut ()>);

impl Com {
    pub fn start() -> Self {
        // SAFETY: đi cặp với Drop, vốn chạy trên cùng luồng vì kiểu này không chuyển luồng được.
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        Self(PhantomData)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: đi cặp với `start`.
        unsafe { CoUninitialize() };
    }
}

/// Chép chuỗi kết thúc bằng 0 do Windows cấp rồi trả lại vùng nhớ.
///
/// # Safety
/// `text` rỗng, hoặc là chuỗi hợp lệ cấp bằng `CoTaskMemAlloc` và chưa ai trả lại.
pub unsafe fn take_text(text: *mut u16) -> Option<Vec<u16>> {
    if text.is_null() {
        return None;
    }
    // SAFETY: theo điều kiện của hàm này.
    unsafe {
        let len = (0..).take_while(|i| *text.add(*i) != 0).count();
        let out = std::slice::from_raw_parts(text, len).to_vec();
        CoTaskMemFree(text.cast());
        Some(out)
    }
}

/// Vị trí của một mục trong Explorer, tự trả lại khi xong.
pub struct Item(*mut ITEMIDLIST);

impl Item {
    pub fn raw(&self) -> *const ITEMIDLIST {
        self.0
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: do Windows cấp, chỉ trả lại một lần.
        unsafe { ILFree(self.0) };
    }
}

/// # Safety
/// `item` rỗng, hoặc do Windows cấp và chưa ai trả lại.
pub unsafe fn take_item(item: *mut ITEMIDLIST) -> Option<Item> {
    (!item.is_null()).then_some(Item(item))
}
