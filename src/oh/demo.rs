//! A small test window and a scripted scenario for two agents. No model is involved.
use offhand_core::*;
use serde_json::{json, Value};
use std::{thread::sleep, time::Duration};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW},
        UI::{Controls::InitCommonControls, HiDpi::*, WindowsAndMessaging::*},
    },
};
const CLASS: PCWSTR = w!("Offhand.Demo");
const PAD: PCWSTR = w!("Offhand.Pad");
const RUN: u32 = WM_APP + 15;
const FINISH: u32 = WM_APP + 17;
const EDIT: i32 = 101;
const APPLY: i32 = 102;
const RESULT: i32 = 103;
const REPEAT: i32 = 104;
const HEADING: i32 = 105;
const CHECK: i32 = 107;
const FIELD: i32 = 108;

/// A plain canvas without controls inside. It can only be used by coordinates.
unsafe extern "system" fn pad(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let s = GetDpiForWindow(h).max(96) as f32 / 96.;
    let edge = (22. * s) as i32;
    let width = rect(h).right - rect(h).left;
    let put = |x: i32| {
        SetWindowLongPtrW(h, GWLP_USERDATA, x.clamp(edge, width - edge) as isize);
        let _ = InvalidateRect(Some(h), None, false);
    };
    match msg {
        WM_MOUSEMOVE if w.0 & 1 != 0 => put(l.0 as i16 as i32),
        WM_LBUTTONDBLCLK => put(width / 2),
        WM_CONTEXTMENU => {
            if let Ok(m) = CreatePopupMenu() {
                for (i, t) in [tr("В начало", "To the start"), tr("В конец", "To the end")]
                    .iter()
                    .enumerate()
                {
                    let _ = AppendMenuW(m, MF_STRING, i + 1, PCWSTR(wide(t).as_ptr()));
                }
                let r = rect(h);
                let id = TrackPopupMenu(
                    m,
                    TPM_RETURNCMD | TPM_NONOTIFY,
                    r.left + edge,
                    r.bottom,
                    None,
                    h,
                    None,
                );
                let _ = DestroyMenu(m);
                match id.0 {
                    1 => put(0),
                    2 => put(width),
                    _ => (),
                }
            }
        }
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut p);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let fill = |r: &RECT, c: u32| {
                let b = CreateSolidBrush(COLORREF(c));
                FillRect(dc, r, b);
                let _ = DeleteObject(b.into());
            };
            fill(&r, 0xfaf6f4);
            let mid = r.bottom / 2;
            let line = RECT {
                left: edge,
                right: r.right - edge,
                top: mid - 1,
                bottom: mid + 1,
            };
            fill(&line, 0xdccfc8);
            let x = (GetWindowLongPtrW(h, GWLP_USERDATA) as i32).max(edge);
            let d = (11. * s) as i32;
            let brush = CreateSolidBrush(COLORREF(0xe35229));
            let old = SelectObject(dc, brush.into());
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let _ = Ellipse(dc, x - d, mid - d, x + d, mid + d);
            SelectObject(dc, pen);
            SelectObject(dc, old);
            let _ = DeleteObject(brush.into());
            let _ = EndPaint(h, &p);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}
unsafe fn say(h: HWND, text: &str) {
    let _ = SetWindowTextW(
        GetDlgItem(Some(h), RESULT).unwrap_or_default(),
        PCWSTR(wide(text).as_ptr()),
    );
}
unsafe fn scenario(h: HWND) -> std::result::Result<(), String> {
    let item = |id| GetDlgItem(Some(h), id).unwrap_or_default();
    let step = |agent: &str, mut q: Value| {
        sleep(Duration::from_millis(850));
        q["window"] = json!(token(h));
        crate::act(&q, agent).map(|_| ())
    };
    let ui =
        crate::engine::Engine::new(h, false).handle(&json!({"cmd":"inspect","filter":"edit"}))?;
    let edit = ui["controls"][0]["id"].clone();
    let text = tr("Привет от второй руки!", "Hello from the other hand!");
    step("Nova", json!({"action":"set","control":edit,"value":text}))?;
    let v = crate::vision::view(h, false);
    let r = rect(item(FIELD));
    let at = |x: i32| (x - v.area.left) as f64 / v.k;
    let y = ((r.top + r.bottom) / 2 - v.area.top) as f64 / v.k;
    let x = r.left + (GetWindowLongPtrW(item(FIELD), GWLP_USERDATA) as i32).max(22);
    let to = if x > (r.left + r.right) / 2 {
        r.left + 40
    } else {
        r.right - 40
    };
    step(
        "Iris",
        json!({"action":"drag","x":at(x),"y":y,"to_x":at(to),"to_y":y,"view":v.token}),
    )?;
    step(
        "Nova",
        json!({"action":"click","control":title(item(APPLY))}),
    )?;
    step(
        "Iris",
        json!({"action":"toggle","control":title(item(CHECK))}),
    )
}
unsafe extern "system" fn handler(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC => {
            let dc = HDC(w.0 as _);
            SetBkMode(dc, TRANSPARENT);
            let heading = GetDlgCtrlID(HWND(l.0 as _)) == HEADING;
            SetTextColor(dc, COLORREF(if heading { 0x261b16 } else { 0x695343 }));
            return LRESULT(GetStockObject(WHITE_BRUSH).0 as isize);
        }
        WM_COMMAND if w.0 as i32 == APPLY => {
            if let Ok(edit) = GetDlgItem(Some(h), EDIT) {
                say(
                    h,
                    &format!("{}: {}", tr("Получено", "Received"), title(edit)),
                );
            }
        }
        WM_COMMAND if w.0 as i32 == REPEAT => {
            let _ = PostMessageW(Some(h), RUN, WPARAM(0), LPARAM(0));
        }
        RUN if GetPropW(h, w!("Busy")).0.is_null() => {
            let _ = SetPropW(h, w!("Busy"), Some(HANDLE(1usize as _)));
            let address = h.0 as usize;
            std::thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let h = hwnd(address);
                let start = std::time::Instant::now();
                while !allowed(h) && start.elapsed().as_secs() < 5 {
                    sleep(Duration::from_millis(100));
                }
                let result = if allowed(h) {
                    scenario(h)
                } else {
                    Err(String::new())
                };
                if let Err(e) = result {
                    eprintln!("{e}");
                    say(
                        h,
                        tr(
                            "Проверьте доступ в панели и повторите.",
                            "Check access in the panel and repeat.",
                        ),
                    );
                }
                let _ = PostMessageW(Some(h), FINISH, WPARAM(0), LPARAM(0));
                CoUninitialize();
            });
        }
        FINISH => {
            let _ = RemovePropW(h, w!("Busy"));
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}
pub fn start() -> std::result::Result<(), String> {
    unsafe { app().map_err(|e| e.message().to_string()) }
}
unsafe fn app() -> Result<()> {
    if FindWindowW(CLASS, None).is_ok() {
        return Ok(());
    }
    InitCommonControls();
    let inst = HINSTANCE(GetModuleHandleW(None)?.0);
    let white = HBRUSH(GetStockObject(WHITE_BRUSH).0);
    let main = WNDCLASSW {
        lpfnWndProc: Some(handler),
        hInstance: inst,
        lpszClassName: CLASS,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hIcon: LoadIconW(Some(inst), PCWSTR(1usize as _)).unwrap_or_default(),
        hbrBackground: white,
        ..Default::default()
    };
    let canvas = WNDCLASSW {
        lpfnWndProc: Some(pad),
        lpszClassName: PAD,
        style: CS_DBLCLKS,
        ..main
    };
    if RegisterClassW(&main) == 0 || RegisterClassW(&canvas) == 0 {
        return Err(Error::from_thread());
    }
    let s = GetDpiForSystem() as f32 / 96.;
    let px = |x: i32| (x as f32 * s) as i32;
    let (width, height) = (px(506), px(376));
    let h = CreateWindowExW(
        WS_EX_NOACTIVATE,
        CLASS,
        PCWSTR(wide(tr("Offhand · Демо", "Offhand · Demo")).as_ptr()),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
        (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
        (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
        width,
        height,
        None,
        None,
        Some(inst),
        None,
    )?;
    let font = |size: i32, weight: i32| {
        CreateFontW(
            -px(size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        )
    };
    let regular = font(15, 400);
    let bold = font(22, 600);
    let none = WINDOW_STYLE(0);
    let edit = WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    let check = WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
    let label = tr("Сообщение", "Message");
    let heading = tr("Два агента в одном окне", "Two agents in one window");
    let about = tr(
        "Nova вводит текст, Iris двигает точку. Ваша мышь свободна.",
        "Nova enters text, Iris drags the dot. Your mouse stays free.",
    );
    let hint = tr("Здесь появится результат.", "The result appears here.");
    for (id, class, text, x, y, w, height, style) in [
        (HEADING, w!("STATIC"), heading, 24, 16, 446, 32, none),
        (106, w!("STATIC"), about, 24, 52, 446, 24, none),
        (100, w!("STATIC"), label, 24, 88, 300, 21, none),
        (EDIT, w!("EDIT"), "", 24, 112, 302, 30, edit),
        (
            APPLY,
            w!("BUTTON"),
            tr("Применить", "Apply"),
            338,
            111,
            132,
            32,
            WS_TABSTOP,
        ),
        (FIELD, PAD, "", 24, 160, 446, 60, none),
        (
            CHECK,
            w!("BUTTON"),
            tr("Готово", "Done"),
            24,
            234,
            200,
            26,
            check,
        ),
        (RESULT, w!("STATIC"), hint, 24, 266, 446, 24, none),
        (
            REPEAT,
            w!("BUTTON"),
            tr("Повторить", "Repeat"),
            24,
            298,
            124,
            32,
            WS_TABSTOP,
        ),
    ] {
        let child = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            PCWSTR(wide(text).as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            px(x),
            px(y),
            px(w),
            px(height),
            Some(h),
            Some(HMENU(id as usize as _)),
            Some(inst),
            None,
        )?;
        let f = if id == HEADING { bold } else { regular };
        SendMessageW(
            child,
            WM_SETFONT,
            Some(WPARAM(f.0 as usize)),
            Some(LPARAM(1)),
        );
    }
    // The demo must not activate itself, but the user can still click into it later.
    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    SetWindowLongPtrW(h, GWL_EXSTYLE, 0);
    PostMessageW(Some(h), RUN, WPARAM(0), LPARAM(0))?;
    let mut m = MSG::default();
    while GetMessageW(&mut m, None, 0, 0).0 > 0 {
        let _ = TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    let _ = DeleteObject(regular.into());
    let _ = DeleteObject(bold.into());
    Ok(())
}
