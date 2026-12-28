//! The separate Windows session: a child session with its own pointer, keyboard and focus.
//! A worker inside it runs the same engine and answers one JSON line per request over a local pipe.
use crate::engine::{Answer, Engine};
use offhand_core::*;
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::windows::io::FromRawHandle,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::{
            Com::*, Pipes::*, RemoteDesktop::*, TaskScheduler::*, Threading::*, Variant::VARIANT,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
    },
};
pub fn own_id() -> u32 {
    unsafe {
        let mut id = 0;
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut id);
        id
    }
}
pub fn child_id() -> Option<u32> {
    unsafe {
        let mut id = u32::MAX;
        WTSGetChildSessionId(&mut id).as_bool().then_some(id)?;
        (id != u32::MAX && id != own_id()).then_some(id)
    }
}
fn pipe(parent: u32) -> String {
    format!(r"\\.\pipe\Offhand.Session.{parent}")
}
pub fn call(q: &Value) -> Answer {
    let name = pipe(own_id());
    let start = Instant::now();
    let mut file = loop {
        match OpenOptions::new().read(true).write(true).open(&name) {
            Ok(f) => break f,
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && start.elapsed().as_secs() < 5 =>
            {
                sleep(Duration::from_millis(30))
            }
            Err(_) => return Err("The separate session is not ready.".into()),
        }
    };
    let lost = |_| "The separate session closed the connection.".to_owned();
    writeln!(file, "{q}").map_err(lost)?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).map_err(lost)?;
    let v: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    match v["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(v["ok"].clone()),
    }
}
fn open(q: &Value) -> Answer {
    let app = wide(q["app"].as_str().unwrap_or(""));
    let args = wide(q["args"].as_str().unwrap_or(""));
    let code = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(app.as_ptr()),
            PCWSTR(args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        )
    };
    if code.0 as usize > 32 {
        Ok(json!({"accepted":true}))
    } else {
        Err("Windows could not open this app.".into())
    }
}
pub fn worker(parent: u32) -> std::result::Result<(), String> {
    // This code uses the real mouse, so it must never run in front of the user.
    if own_id() == parent || own_id() == unsafe { WTSGetActiveConsoleSessionId() } {
        return Err("The worker runs only inside a separate session.".into());
    }
    let mut engine = Engine::new(HWND::default(), true);
    let name = wide(&pipe(parent));
    loop {
        let served = unsafe {
            let h = CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                1 << 20,
                1 << 16,
                0,
                None,
            );
            if h.is_invalid() {
                return Err(Error::from_thread().message().to_string());
            }
            if let Err(e) = ConnectNamedPipe(h, None) {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                    let _ = CloseHandle(h);
                    continue;
                }
            }
            File::from_raw_handle(h.0)
        };
        let mut line = String::new();
        let mut input = BufReader::new(&served);
        if input.read_line(&mut line).is_err() || line.is_empty() {
            continue;
        }
        let q: Value = serde_json::from_str(&line).unwrap_or_default();
        let cmd = q["cmd"].as_str().unwrap_or("");
        let answer = match cmd {
            "ping" => Ok(json!({"session":own_id()})),
            "open" => open(&q),
            _ => {
                // Actions stay with the window that was located a moment ago.
                if cmd != "act" {
                    engine.h = unsafe {
                        let front = GetForegroundWindow();
                        if front.0.is_null() {
                            GetDesktopWindow()
                        } else {
                            front
                        }
                    };
                }
                engine.handle(&q)
            }
        };
        let reply = match answer {
            Ok(v) => json!({"ok":v}),
            Err(e) => json!({"error":e}),
        };
        let _ = writeln!(&served, "{reply}");
        let _ = unsafe {
            use std::os::windows::io::AsRawHandle;
            windows::Win32::Storage::FileSystem::FlushFileBuffers(HANDLE(served.as_raw_handle()))
        };
    }
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}
/// A one-time scheduled task is the documented way to start a program in another session of the
/// same user without administrator rights. The task is removed right after the start.
unsafe fn launch(session: u32) -> Result<()> {
    let exe = std::env::current_exe().map_err(|_| Error::from(E_FAIL))?;
    let args = format!(
        "--headless \"{}\" session-worker {}",
        exe.display(),
        own_id()
    );
    let task = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Principals><Principal id="A"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals><Settings><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Hidden>true</Hidden></Settings><Actions Context="A"><Exec><Command>conhost.exe</Command><Arguments>{}</Arguments></Exec></Actions></Task>"#,
        xml(&args)
    );
    let none = VARIANT::default();
    let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
    service.Connect(&none, &none, &none, &none)?;
    let folder = service.GetFolder(&BSTR::from("\\"))?;
    let name = BSTR::from(format!("Offhand session {}", own_id()));
    let registered = folder.RegisterTask(
        &name,
        &BSTR::from(task),
        TASK_CREATE_OR_UPDATE.0,
        &none,
        &none,
        TASK_LOGON_INTERACTIVE_TOKEN,
        &none,
    )?;
    let run = registered.RunEx(
        &none,
        TASK_RUN_USE_SESSION_ID.0,
        session as i32,
        &BSTR::new(),
    );
    if run.is_ok() {
        sleep(Duration::from_millis(1500));
    }
    let _ = folder.DeleteTask(&name, 0);
    run.map(|_| ())
}
/// Waits for the desktop of the child session and starts the worker there.
pub fn bring_up() -> std::result::Result<(), String> {
    let start = Instant::now();
    let mut launched: Option<Instant> = None;
    // The user may have to type a password first, so be patient.
    while start.elapsed().as_secs() < 300 {
        if let Some(id) = child_id() {
            if call(&json!({"cmd":"ping"})).is_ok() {
                return Ok(());
            }
            if launched.is_none_or(|t| t.elapsed().as_secs() > 12) {
                launched = Some(Instant::now());
                let _ = unsafe { launch(id) };
            }
        }
        sleep(Duration::from_millis(500));
    }
    Err("The separate session did not start.".into())
}
pub fn end() {
    unsafe {
        if let Some(id) = child_id() {
            let _ = WTSLogoffSession(None, id, false);
        }
    }
}
/// Runs elevated, once per computer.
pub fn enable() -> std::result::Result<(), String> {
    unsafe {
        WTSEnableChildSessions(true)
            .ok()
            .map_err(|e| e.message().to_string())
    }
}
