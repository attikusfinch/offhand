//! Name and icon of the program behind a window.
use offhand_core::*;
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Imaging::*},
        Storage::FileSystem::*,
        System::{Com::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
fn path(h: HWND) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid(h)).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}
/// The name from the program's own description, as Task Manager shows it.
fn described(path: &str) -> Option<String> {
    unsafe {
        let file = wide(path);
        let file = PCWSTR(file.as_ptr());
        let size = GetFileVersionInfoSizeW(file, None);
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(file, None, size, data.as_mut_ptr() as _).ok()?;
        let query = |key: &str| {
            let key = wide(key);
            let (mut p, mut n) = (std::ptr::null_mut(), 0);
            VerQueryValueW(data.as_ptr() as _, PCWSTR(key.as_ptr()), &mut p, &mut n)
                .as_bool()
                .then_some((p as *const u16, n as usize))
                .filter(|(p, n)| !p.is_null() && *n > 1)
        };
        let (lang, _) = query("\\VarFileInfo\\Translation")?;
        let (p, n) = query(&format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
            *lang,
            *lang.add(1)
        ))?;
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        let s = s.trim_end_matches('\0').trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
}
pub fn name(h: HWND) -> String {
    let path = path(h).unwrap_or_default();
    let file = path.rsplit('\\').next().unwrap_or("").to_owned();
    // Store apps share one host process, whose own name means nothing to the user.
    if file.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        return title(h);
    }
    described(&path)
        .filter(|s| s.chars().count() <= 40)
        .unwrap_or_else(|| file.trim_end_matches(".exe").to_owned())
}
unsafe fn handle(h: HWND) -> Option<HICON> {
    for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
        let mut r = 0;
        SendMessageTimeoutW(
            h,
            WM_GETICON,
            WPARAM(kind as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            60,
            Some(&mut r),
        );
        if r != 0 {
            return Some(HICON(r as _));
        }
    }
    let class = GetClassLongPtrW(h, GCLP_HICON);
    (class != 0).then_some(HICON(class as _))
}
pub fn icon(h: HWND) -> Option<IWICBitmapSource> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let convert = |i: HICON| {
            let b = factory.CreateBitmapFromHICON(i).ok()?;
            WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &b).ok()
        };
        if let Some(b) = handle(h).and_then(convert) {
            return Some(b);
        }
        let file = wide(&path(h)?);
        let mut info = SHFILEINFOW::default();
        SHGetFileInfoW(
            PCWSTR(file.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        let b = convert(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        b
    }
}
/// Windows the user can see and choose, in the order of recent use.
pub fn windows() -> Vec<HWND> {
    unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
        if cloaked == 0
            && IsWindowVisible(h).as_bool()
            && pid(h) != std::process::id()
            && !title(h).is_empty()
            && !matches!(class(h).as_str(), "Progman" | "Offhand.Viewer")
            && GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize == 0
        {
            (*(l.0 as *mut Vec<HWND>)).push(h)
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as _));
    }
    list
}
