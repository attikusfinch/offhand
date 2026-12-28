//! Icon in the notification area.
use super::*;
use std::sync::OnceLock;

pub const CALLBACK: u32 = WM_APP + 21;
pub const RESTORE: u32 = WM_APP + 22;
pub const RETRY: usize = 3;
const KEY_SELECT: u32 = NIN_SELECT | 1;
const ICON: u32 = 1;

pub unsafe fn restart_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")))
}
fn data(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: ICON,
        ..Default::default()
    }
}
unsafe fn tip(h: HWND, selected: bool, paused: bool) -> NOTIFYICONDATAW {
    let mut d = data(h);
    d.uFlags = NIF_TIP | NIF_SHOWTIP;
    let text = wide(if !selected {
        tr("Offhand: выберите окна", "Offhand: choose windows")
    } else if paused {
        tr("Offhand: на паузе", "Offhand: paused")
    } else {
        tr("Offhand: агенты могут работать", "Offhand: agents can work")
    });
    d.szTip[..text.len()].copy_from_slice(&text);
    d
}
impl Panel {
    pub unsafe fn register_icon(&mut self) {
        let mut d = tip(self.h, !self.apps.is_empty(), self.paused);
        d.uCallbackMessage = CALLBACK;
        let size = GetSystemMetrics(SM_CXSMICON);
        d.hIcon = GetModuleHandleW(None)
            .and_then(|m| {
                LoadImageW(
                    Some(m.into()),
                    PCWSTR(1usize as _),
                    IMAGE_ICON,
                    size,
                    size,
                    LR_SHARED,
                )
            })
            .map(|i| HICON(i.0))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        d.uFlags |= NIF_ICON | NIF_MESSAGE;
        self.has_icon =
            Shell_NotifyIconW(NIM_ADD, &d).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &d).as_bool();
        if self.has_icon {
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.icon_v4 = Shell_NotifyIconW(NIM_SETVERSION, &d).as_bool();
            let _ = KillTimer(Some(self.h), RETRY);
        } else {
            self.hidden = false;
            SetTimer(Some(self.h), RETRY, 3000, None);
        }
        let _ = self.paint();
    }
    pub unsafe fn update_icon(&mut self) {
        let d = tip(self.h, !self.apps.is_empty(), self.paused);
        if self.has_icon && !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            self.register_icon();
        }
    }
    pub unsafe fn show_panel(&mut self, visible: bool) {
        if visible || !self.has_icon {
            self.hidden = false;
            let _ = self.paint();
        } else {
            self.hidden = true;
            self.hover = None;
            let _ = ShowWindow(self.h, SW_HIDE);
        }
    }
}
pub unsafe fn remove(h: HWND) {
    let _ = Shell_NotifyIconW(NIM_DELETE, &data(h));
}
pub unsafe fn callback(h: HWND, w: WPARAM, l: LPARAM) {
    let v4 = with(|a| a.icon_v4);
    let code = l.0 as u32 & 0xffff;
    if v4 && ((l.0 as u32) >> 16) != ICON {
        return;
    }
    match code {
        NIN_SELECT | KEY_SELECT => with(|a| a.show_panel(a.hidden)),
        WM_LBUTTONUP if !v4 => with(|a| a.show_panel(a.hidden)),
        WM_CONTEXTMENU | WM_RBUTTONUP if !v4 || code == WM_CONTEXTMENU => {
            let mut p = POINT {
                x: w.0 as i16 as i32,
                y: (w.0 >> 16) as i16 as i32,
            };
            if !v4 || (p.x == -1 && p.y == -1) {
                let _ = GetCursorPos(&mut p);
            }
            let _ = menu(h, p);
        }
        _ => (),
    }
}
unsafe fn menu(h: HWND, p: POINT) -> Result<()> {
    let (hidden, selected, paused) = with(|a| (a.hidden, !a.apps.is_empty(), a.paused));
    let m = CreatePopupMenu()?;
    // The popup runs a nested message loop. Don't hold a borrow of the state across it.
    let result = (|| -> Result<i32> {
        let add = |id: usize, on: bool, text: &str| {
            let flags = if on { MF_STRING } else { MF_STRING | MF_GRAYED };
            AppendMenuW(m, flags, id, PCWSTR(wide(text).as_ptr()))
        };
        let show = if hidden {
            tr("Показать панель", "Show panel")
        } else {
            tr("Скрыть панель", "Hide panel")
        };
        let pause = if paused {
            tr("Продолжить", "Resume")
        } else {
            tr("Пауза", "Pause")
        };
        add(1, true, show)?;
        add(2, selected, pause)?;
        add(3, selected, tr("Убрать все окна", "Remove all windows"))?;
        AppendMenuW(m, MF_SEPARATOR, 0, None)?;
        add(4, true, tr("Выйти из Offhand", "Quit Offhand"))?;
        let _ = SetForegroundWindow(h);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            p.x,
            p.y,
            None,
            h,
            None,
        )
        .0;
        let _ = PostMessageW(Some(h), WM_NULL, WPARAM(0), LPARAM(0));
        Ok(id)
    })();
    DestroyMenu(m)?;
    let _ = Shell_NotifyIconW(NIM_SETFOCUS, &data(h));
    match result? {
        1 => with(|a| a.show_panel(hidden)),
        2 => with(|a| {
            if a.paused == paused {
                a.toggle_pause()
            }
        }),
        3 => with(|a| {
            for key in a.apps.iter().map(Panel::key).collect::<Vec<_>>() {
                a.remove(key)
            }
        }),
        4 => DestroyWindow(h)?,
        _ => (),
    }
    Ok(())
}
