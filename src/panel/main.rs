//! The panel: the user's switchboard. It decides which windows agents may touch and shows their work.
#![windows_subsystem = "windows"]
mod apps;
mod marker;
mod paint;
mod tray;
mod ui;
use marker::{Marker, LIFE};
use offhand_core::*;
use paint::Canvas;
use serde_json::{json, Value};
use std::{cell::RefCell, os::windows::process::CommandExt, process::Command, time::Instant};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Imaging::IWICBitmapSource,
        System::{
            Com::*, LibraryLoader::GetModuleHandleW, Registry::*, RemoteDesktop::*,
            SystemInformation::GetLocalTime, Threading::*,
        },
        UI::{
            Controls::WM_MOUSELEAVE, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
            WindowsAndMessaging::*,
        },
    },
};
const OVER: PCWSTR = w!("Offhand.Cursor");
const DEMO: u32 = WM_APP + 10;
const NOTICE: u32 = WM_APP + 11;
const ENABLED: u32 = WM_APP + 12;
const HISTORY_LIMIT: usize = 200;
/// Dark enough for white labels, and distinct from each other.
const COLORS: [u32; 6] = [0x2952e3, 0xa21caf, 0x9a4508, 0x0b6480, 0x6d4aff, 0x475569];
const RED: u32 = 0xc4262e;

/// What one agent did last in one place.
struct Trace {
    agent: String,
    color: u32,
    verb: &'static str,
    label: String,
    from: (f32, f32),
    to: Option<(f32, f32)>,
    at: Instant,
    busy: bool,
    error: bool,
}
impl Trace {
    fn live(&self) -> bool {
        self.at.elapsed().as_secs_f32() < if self.busy { 20. } else { 4. }
    }
}
struct App {
    /// Null for the separate session.
    h: HWND,
    pid: u32,
    name: String,
    title: String,
    icon: Option<IWICBitmapSource>,
    size: (i32, i32),
    traces: Vec<Trace>,
}
struct Entry {
    n: usize,
    time: String,
    key: usize,
    place: String,
    agent: String,
    color: u32,
    op: String,
    label: String,
    error: bool,
    undo: Value,
    undone: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Session {
    Off,
    Starting,
    Ready,
}
#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Closed,
    Windows,
    History,
    Setup,
}
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Pause,
    History,
    Hide,
    Close,
    Show(usize),
    Remove(usize),
    Pick,
    Choose(usize),
    Setup,
    Enable,
    Undo(usize),
}
/// One entry in the list of windows that can be added.
struct Choice {
    h: HWND,
    name: String,
    title: String,
    icon: Option<IWICBitmapSource>,
}
struct Panel {
    h: HWND,
    canvas: Canvas,
    s: f32,
    apps: Vec<App>,
    paused: bool,
    hotkey: bool,
    hidden: bool,
    has_icon: bool,
    icon_v4: bool,
    motion: bool,
    session: Session,
    /// The separate desktop is on, but works only after the next sign-in to Windows.
    sign_in_again: bool,
    notice: Option<(String, bool, Instant)>,
    drawer: Drawer,
    choices: Vec<Choice>,
    scroll: f32,
    height: f32,
    goal: f32,
    markers: Vec<Marker>,
    agents: Vec<String>,
    history: Vec<Entry>,
    count: usize,
    demo: Option<(u32, Instant)>,
    zones: Vec<ui::Zone>,
    hover: Option<Act>,
    focus: Option<usize>,
    down: Option<Act>,
}
/// One event from an agent, already checked.
struct Step<'a> {
    kind: &'a str,
    agent: &'a str,
    color: u32,
    op: &'a str,
    label: &'a str,
    /// Where the action begins and where it ends, relative to the window.
    from: Option<(i32, i32)>,
    to: Option<(i32, i32)>,
}
fn verb(op: &str) -> &'static str {
    match op {
        "read" => tr("Чтение", "Reading"),
        "click" => tr("Нажатие", "Click"),
        "double" => tr("Двойной клик", "Double click"),
        "menu" => tr("Меню", "Menu"),
        "set" => tr("Ввод", "Entry"),
        "type" => tr("Набор", "Typing"),
        "key" => tr("Клавиша", "Key"),
        "toggle" => tr("Переключение", "Toggle"),
        "select" => tr("Выбор", "Select"),
        "up" | "down" => tr("Прокрутка", "Scroll"),
        "drag" => tr("Перенос", "Drag"),
        "point" => tr("Указатель", "Pointer"),
        "inspect" => tr("Осмотр", "Inspect"),
        "snapshot" => tr("Снимок", "Snapshot"),
        "open" => tr("Запуск", "Open"),
        "undo" => tr("Отмена", "Undo"),
        _ => tr("Действие", "Action"),
    }
}
fn short(s: &str, n: usize) -> String {
    let mut t = s
        .chars()
        .filter(|c| !c.is_control())
        .take(n)
        .collect::<String>();
    if s.chars().count() > n {
        t.push('…')
    }
    t
}
fn helper() -> Command {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut c = Command::new(exe.with_file_name("oh.exe"));
    c.creation_flags(CREATE_NO_WINDOW.0);
    c
}
impl Panel {
    fn key(a: &App) -> usize {
        if a.h.0.is_null() {
            SESSION_KEY
        } else {
            a.h.0 as usize
        }
    }
    fn say(&mut self, text: &str, bad: bool) {
        self.notice = Some((text.into(), bad, Instant::now()));
    }
    unsafe fn publish(&mut self) {
        let list = self
            .apps
            .iter()
            .filter(|a| !a.h.0.is_null())
            .map(|a| a.h)
            .collect::<Vec<_>>();
        if !grant(self.h, &list, self.session == Session::Ready, self.paused) {
            self.paused = true;
            grant(self.h, &[], false, true);
        }
        if self.paused {
            self.markers.clear();
        }
        self.markers.retain(|m| list.contains(&m.target));
        self.update_icon();
        self.refresh();
    }
    unsafe fn add(&mut self, h: HWND) {
        if self.apps.iter().any(|a| a.h == h) {
            return;
        }
        if self.apps.iter().filter(|a| !a.h.0.is_null()).count() >= MAX_WINDOWS {
            self.say(tr("Можно выбрать до 8 окон", "Up to 8 windows"), false);
            self.refresh();
            return;
        }
        let r = rect(h);
        let app = App {
            h,
            pid: pid(h),
            name: apps::name(h),
            title: title(h),
            icon: apps::icon(h),
            size: ((r.right - r.left).max(1), (r.bottom - r.top).max(1)),
            traces: Vec::new(),
        };
        // The session keeps the last place in the list.
        let at = self
            .apps
            .iter()
            .position(|a| a.h.0.is_null())
            .unwrap_or(self.apps.len());
        self.apps.insert(at, app);
        self.publish();
    }
    unsafe fn remove(&mut self, key: usize) {
        if key == SESSION_KEY {
            self.session = Session::Off;
            if let Ok(v) = FindWindowW(VIEWER, None) {
                let _ = PostMessageW(Some(v), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        self.apps.retain(|a| Self::key(a) != key);
        if self.apps.is_empty() {
            self.paused = false
        }
        self.publish();
    }
    unsafe fn toggle_pause(&mut self) {
        if !self.apps.is_empty() {
            self.paused = !self.paused;
            self.notice = None;
            self.publish()
        }
    }
    unsafe fn open(&mut self, d: Drawer) {
        self.drawer = if self.drawer == d { Drawer::Closed } else { d };
        self.scroll = 0.;
        self.focus = None;
        self.choices.clear();
        if self.drawer == Drawer::Windows {
            self.choices = apps::windows()
                .into_iter()
                .map(|h| Choice {
                    h,
                    name: apps::name(h),
                    title: title(h),
                    icon: apps::icon(h),
                })
                .collect();
        }
        self.refresh();
    }
    /// The reply to the agent: 1 is accepted, above 1 is a history number plus one.
    unsafe fn receive(&mut self, v: &Value) -> Option<usize> {
        let kind = v["t"].as_str()?;
        if kind == "session" {
            self.session_state(v["state"].as_str()?);
            return Some(1);
        }
        if kind == "undone" {
            let n = v["n"].as_u64()? as usize;
            self.history.iter_mut().find(|e| e.n == n)?.undone = true;
            self.refresh();
            return Some(1);
        }
        let key = v["window"].as_u64()? as usize;
        let i = self.apps.iter().position(|a| Self::key(a) == key)?;
        if self.paused || (key != SESSION_KEY && pid(self.apps[i].h) != self.apps[i].pid) {
            return None;
        }
        let agent = short(v["agent"].as_str()?, 16);
        let op = v["op"].as_str()?;
        if kind == "focus" {
            self.paused = true;
            self.say(
                tr(
                    "Окно забрало фокус, агенты на паузе",
                    "A window took focus, agents are paused",
                ),
                true,
            );
            self.publish();
            return Some(1);
        }
        let slot = match self.agents.iter().position(|a| *a == agent) {
            Some(i) => i,
            None => {
                if self.agents.len() >= 64 {
                    self.agents.clear()
                }
                self.agents.push(agent.clone());
                self.agents.len() - 1
            }
        };
        let n = |k: &str| v[k].as_i64().and_then(|n| i32::try_from(n).ok());
        let label = short(v["label"].as_str().unwrap_or(""), 80);
        let from = n("x").zip(n("y"));
        let step = Step {
            kind,
            agent: &agent,
            color: COLORS[slot % COLORS.len()],
            op,
            label: &label,
            from,
            to: n("x2").zip(n("y2")).or(from),
        };
        if let Some(size) = n("w").zip(n("h")) {
            self.apps[i].size = (size.0.max(1), size.1.max(1));
        }
        self.trace(i, &step);
        if key != SESSION_KEY {
            self.mark(hwnd(key), &step);
        }
        SetTimer(Some(self.h), 2, 16, None);
        let logged = matches!(kind, "ok" | "error") && !matches!(op, "read" | "point" | "undo")
            || op == "open";
        let mut answer = 1;
        if logged {
            self.count += 1;
            let t = GetLocalTime();
            self.history.push(Entry {
                n: self.count,
                time: format!("{:02}:{:02}", t.wHour, t.wMinute),
                key,
                place: self.apps[i].name.clone(),
                agent: agent.clone(),
                color: step.color,
                op: op.into(),
                label: label.clone(),
                error: kind == "error",
                undo: v["undo"].clone(),
                undone: false,
            });
            if self.history.len() > HISTORY_LIMIT {
                self.history.remove(0);
            }
            answer = self.count + 1;
        }
        let _ = self.paint();
        Some(answer)
    }
    fn trace(&mut self, i: usize, s: &Step) {
        let a = &mut self.apps[i];
        let part = |v: i32, n: i32| (v as f32 / n as f32).clamp(0.02, 0.98);
        let place = |p: (i32, i32)| (part(p.0, a.size.0), part(p.1, a.size.1));
        let (from, to) = (s.from.map(place), s.to.map(place));
        let old = a.traces.iter().position(|t| t.agent == s.agent);
        let old = old.map(|i| a.traces.remove(i));
        let before = old.as_ref().and_then(|t| t.to);
        // The end of an action must not restart the movement that began with it.
        let same = matches!(s.kind, "ok" | "error");
        a.traces.push(Trace {
            agent: s.agent.into(),
            color: s.color,
            verb: verb(s.op),
            label: s.label.into(),
            from: match &old {
                Some(t) if same => t.from,
                _ if from != to => from.unwrap_or((0.5, 0.5)),
                _ => before.or(to).unwrap_or((0.5, 0.5)),
            },
            to: to.or(before),
            at: match &old {
                Some(t) if same && t.at.elapsed().as_millis() < 900 => t.at,
                _ => Instant::now(),
            },
            busy: s.kind == "start",
            error: s.kind == "error",
        });
        if a.traces.len() > 6 {
            a.traces.remove(0);
        }
    }
    unsafe fn mark(&mut self, target: HWND, s: &Step) {
        let (Some(from), Some(to)) = (s.from, s.to) else {
            return;
        };
        let motion = self.motion;
        let find = |list: &[Marker]| {
            list.iter()
                .position(|m| m.agent == s.agent && m.target == target)
        };
        if s.kind == "start" {
            let i = match find(&self.markers) {
                Some(i) => i,
                None => {
                    if self.markers.len() >= 8 {
                        self.markers.remove(0);
                    }
                    let Ok(m) = Marker::new(target, s.agent, s.color, from) else {
                        return;
                    };
                    self.markers.push(m);
                    self.markers.len() - 1
                }
            };
            let m = &mut self.markers[i];
            m.from = if from == to { m.to } else { from };
            m.travel = match (motion, from == to) {
                (false, _) => 0.,
                (true, true) => 0.24,
                (true, false) => 0.45,
            };
            m.to = to;
            m.start = Instant::now();
            m.verb = verb(s.op);
            m.raise();
        }
        if let Some(i) = find(&self.markers) {
            let m = &mut self.markers[i];
            m.done = s.kind != "start";
            m.error = s.kind == "error";
            let _ = m.draw();
        }
    }
    unsafe fn session_state(&mut self, state: &str) {
        match state {
            "ready" if self.session == Session::Starting => {
                self.session = Session::Ready;
                self.publish()
            }
            "closed" | "failed" if self.session != Session::Off => {
                if self.session == Session::Starting {
                    self.say(
                        tr("Рабочий стол не запустился", "The desktop did not start"),
                        true,
                    )
                }
                self.remove(SESSION_KEY)
            }
            _ => (),
        }
    }
    unsafe fn start_session(&mut self) {
        if self.session != Session::Off {
            return;
        }
        self.drawer = Drawer::Closed;
        if helper().arg("session-host").spawn().is_err() {
            self.say(tr("Не найден oh.exe", "oh.exe is missing"), true);
            self.refresh();
            return;
        }
        self.session = Session::Starting;
        self.apps.push(App {
            h: HWND::default(),
            pid: 0,
            name: tr("Отдельный рабочий стол", "Separate desktop").into(),
            title: String::new(),
            icon: None,
            size: (1440, 900),
            traces: Vec::new(),
        });
        self.publish();
    }
    unsafe fn tick(&mut self, fast: bool) {
        if fast {
            self.markers
                .retain(|m| m.start.elapsed().as_secs_f32() < LIFE);
            for m in &self.markers {
                let _ = m.draw();
            }
            let _ = self.paint();
            let live = self.apps.iter().any(|a| a.traces.iter().any(Trace::live));
            if self.height == self.goal && !live && self.markers.is_empty() {
                let _ = KillTimer(Some(self.h), 2);
            }
            return;
        }
        let mut dirty = false;
        let gone = self
            .apps
            .iter()
            .filter(|a| !a.h.0.is_null() && pid(a.h) != a.pid)
            .map(Self::key)
            .collect::<Vec<_>>();
        for key in gone {
            self.remove(key);
        }
        for a in self.apps.iter_mut().filter(|a| !a.h.0.is_null()) {
            let now = title(a.h);
            if now != a.title {
                a.title = now;
                dirty = true;
            }
        }
        let old = |n: &(String, bool, Instant)| n.2.elapsed().as_secs() > 6;
        if self
            .notice
            .as_ref()
            .is_some_and(|n| old(n) && !(self.paused && n.1))
        {
            self.notice = None;
            dirty = true;
        }
        if let Some((id, t)) = self.demo {
            match FindWindowW(w!("Offhand.Demo"), None) {
                Ok(h) if pid(h) == id && IsWindowVisible(h).as_bool() => {
                    self.demo = None;
                    self.paused = false;
                    self.add(h);
                }
                _ if t.elapsed().as_secs() > 5 => self.demo = None,
                _ => (),
            }
        }
        if dirty {
            self.refresh();
        }
    }
    /// Repaint, and keep repainting while the height is changing.
    unsafe fn refresh(&mut self) {
        let _ = self.paint();
        if self.goal != self.height {
            SetTimer(Some(self.h), 2, 16, None);
        }
    }
    fn answer(&self, q: &Value) -> Value {
        let result = |e: &Entry| match (e.error, e.undone) {
            (true, _) => "error",
            (_, true) => "undone",
            _ => "ok",
        };
        match q["q"].as_str() {
            Some("history") => {
                let list = self
                    .history
                    .iter()
                    .rev()
                    .take(50)
                    .map(|e| {
                        json!({
                            "number":e.n,"time":e.time,"agent":e.agent,"window":e.place,"action":e.op,
                            "target":e.label,"result":result(e),"undo":e.undo.is_object() && !e.undone
                        })
                    })
                    .collect::<Vec<_>>();
                json!({"actions":list})
            }
            Some("undo") => self
                .history
                .iter()
                .find(|e| Some(e.n as u64) == q["n"].as_u64() && !e.undone)
                .map_or(json!({}), |e| json!({"window":e.key,"undo":e.undo})),
            _ => json!({}),
        }
    }
}
thread_local! {static STATE: RefCell<Option<Panel>> = const { RefCell::new(None) };}
fn with<T: Default>(f: impl FnOnce(&mut Panel) -> T) -> T {
    STATE.with(|a| {
        a.try_borrow_mut()
            .ok()
            .and_then(|mut s| s.as_mut().map(f))
            .unwrap_or_default()
    })
}
unsafe fn scale(h: HWND) -> f32 {
    GetDpiForWindow(h).max(96) as f32 / 96.
}
unsafe fn window(class: PCWSTR, ex: WINDOW_EX_STYLE, x: i32, y: i32) -> Result<HWND> {
    CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | ex,
        class,
        w!("Offhand"),
        WS_POPUP,
        x,
        y,
        1,
        1,
        None,
        None,
        Some(GetModuleHandleW(None)?.into()),
        None,
    )
}
unsafe fn demo() {
    with(|a| {
        if let Ok(h) = FindWindowW(w!("Offhand.Demo"), None) {
            a.paused = false;
            a.notice = None;
            a.add(h);
            a.publish();
            let _ = PostMessageW(Some(h), WM_APP + 15, WPARAM(0), LPARAM(0));
            return;
        }
        match helper().arg("demo").spawn() {
            Ok(child) => a.demo = Some((child.id(), Instant::now())),
            Err(_) => {
                a.say(tr("Не найден oh.exe", "oh.exe is missing"), true);
                a.refresh();
            }
        }
    })
}
const SETTINGS: PCWSTR = w!("Software\\Offhand");
const SIGN_IN: PCWSTR = w!("EnabledDuringSignIn");
/// When the user signed in to Windows.
unsafe fn sign_in() -> Option<i64> {
    let (mut p, mut n) = (PWSTR::null(), 0);
    WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfo, &mut p, &mut n).ok()?;
    let time = (n as usize >= size_of::<WTSINFOW>())
        .then(|| p.0.cast::<WTSINFOW>().read_unaligned().LogonTime);
    WTSFreeMemory(p.0.cast());
    time
}
/// Windows opens the separate desktop without a password only when the user has signed in
/// after it was turned on. So the sign-in that turned it on has to end first.
unsafe fn remember_sign_in() {
    if let Some(t) = sign_in() {
        let data = Some(&raw const t as *const _);
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, SETTINGS, SIGN_IN, REG_QWORD.0, data, 8);
    }
}
unsafe fn same_sign_in() -> bool {
    let (mut t, mut n) = (0i64, 8);
    let read = RegGetValueW(
        HKEY_CURRENT_USER,
        SETTINGS,
        SIGN_IN,
        RRF_RT_REG_QWORD,
        None,
        Some(&raw mut t as *mut _),
        Some(&mut n),
    );
    read.is_ok() && sign_in() == Some(t)
}
/// Asks Windows for administrator consent. The user sees the standard prompt.
fn enable(panel: usize) {
    std::thread::spawn(move || unsafe {
        let exe = std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("oh.exe");
        let file = wide(&exe.display().to_string());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: w!("session-enable"),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        let mut code = 1;
        if ShellExecuteExW(&mut info).is_ok() && !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, 30_000);
            let _ = GetExitCodeProcess(info.hProcess, &mut code);
            let _ = CloseHandle(info.hProcess);
        }
        let ok = WPARAM((code == 0) as usize);
        let _ = PostMessageW(Some(hwnd(panel)), ENABLED, ok, LPARAM(0));
    });
}
fn undo(panel: usize, n: usize) {
    std::thread::spawn(move || {
        let done = helper()
            .args(["--agent", tr("Вы", "You"), "undo", &n.to_string()])
            .status()
            .is_ok_and(|s| s.success());
        if !done {
            unsafe {
                let _ = PostMessageW(Some(hwnd(panel)), NOTICE, WPARAM(0), LPARAM(0));
            }
        }
    });
}
unsafe fn run(h: HWND, act: Act) {
    match act {
        Act::Pause => with(|a| a.toggle_pause()),
        Act::History => with(|a| a.open(Drawer::History)),
        Act::Pick => with(|a| a.open(Drawer::Windows)),
        Act::Hide => with(|a| a.show_panel(false)),
        Act::Close => {
            let _ = DestroyWindow(h);
        }
        Act::Setup => with(|a| a.open(Drawer::Setup)),
        Act::Enable => {
            let mut on = BOOL(0);
            if WTSIsChildSessionsEnabled(&mut on).as_bool() && on.as_bool() {
                with(|a| a.start_session())
            } else {
                enable(h.0 as usize)
            }
        }
        Act::Show(key) => show(key),
        Act::Remove(key) => with(|a| a.remove(key)),
        Act::Choose(key) => with(|a| {
            if a.apps.iter().any(|x| Panel::key(x) == key) {
                a.remove(key)
            } else {
                a.add(hwnd(key))
            }
        }),
        Act::Undo(n) => undo(h.0 as usize, n),
    }
}
/// The user clicked a program in the list, so bringing it forward is what they asked for.
unsafe fn show(key: usize) {
    if key == SESSION_KEY {
        if let Ok(v) = FindWindowW(VIEWER, None) {
            let _ = AllowSetForegroundWindow(pid(v));
            let edge = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let parked = rect(v).left >= edge;
            let _ = PostMessageW(Some(v), VIEWER_SHOW, WPARAM(parked as usize), LPARAM(0));
        }
        return;
    }
    let t = hwnd(key);
    if IsIconic(t).as_bool() {
        let _ = ShowWindowAsync(t, SW_RESTORE);
    }
    let _ = SetForegroundWindow(t);
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = |l: LPARAM| {
        let s = scale(h);
        (l.0 as i16 as f32 / s, (l.0 >> 16) as i16 as f32 / s)
    };
    match msg {
        WM_COPYDATA => match unpack(l) {
            Some((EVENT, v)) => return LRESULT(with(|a| a.receive(&v)).unwrap_or(0) as isize),
            Some((ASK, v)) => {
                // Answer after the state is released: sending can re-enter this function.
                let reply = with(|a| a.answer(&v)).to_string();
                packet(HWND(w.0 as _), h, REPLY, &reply, 1000);
                return LRESULT(1);
            }
            _ => (),
        },
        tray::CALLBACK => tray::callback(h, w, l),
        tray::RESTORE => with(|a| a.show_panel(true)),
        NOTICE => with(|a| {
            a.say(
                tr(
                    "Не удалось отменить: поле изменилось",
                    "Cannot undo: the control has changed",
                ),
                false,
            );
            a.refresh()
        }),
        ENABLED => with(|a| {
            if w.0 == 1 {
                remember_sign_in();
                a.sign_in_again = true;
                a.refresh()
            } else {
                a.say(
                    tr("Без согласия не получится", "Consent is needed for this"),
                    false,
                );
                a.refresh()
            }
        }),
        WM_TIMER if w.0 == tray::RETRY => with(|a| a.register_icon()),
        WM_TIMER => with(|a| a.tick(w.0 == 2)),
        _ if msg != 0 && msg == tray::restart_message() => with(|a| a.register_icon()),
        WM_HOTKEY => with(|a| {
            if !a.apps.is_empty() {
                a.paused = true;
                a.publish()
            }
        }),
        DEMO => demo(),
        WM_MOUSEMOVE => {
            let p = at(l);
            with(|a| a.point(Some(p)));
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut t);
        }
        WM_MOUSELEAVE => with(|a| a.point(None)),
        WM_MOUSEWHEEL => with(|a| {
            a.scroll -= (w.0 >> 16) as i16 as f32 / 120. * 68.;
            a.refresh()
        }),
        WM_LBUTTONDOWN => {
            let (x, y) = at(l);
            let act = with(|a| {
                a.focus = None;
                a.down = a.hit(x, y);
                let _ = a.paint();
                a.down
            });
            if act.is_none() {
                let _ = ReleaseCapture();
                SendMessageW(
                    h,
                    WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    Some(LPARAM(GetMessagePos() as isize)),
                );
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = at(l);
            let act = with(|a| {
                let down = a.down.take();
                a.hit(x, y).filter(|x| Some(*x) == down)
            });
            if let Some(act) = act {
                run(h, act)
            }
            with(|a| a.refresh());
        }
        WM_KEYDOWN => {
            let key = VIRTUAL_KEY(w.0 as u16);
            if key == VK_TAB {
                let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
                with(|a| a.next(back))
            } else if key == VK_RETURN || key == VK_SPACE {
                if let Some(act) = with(|a| a.focused()) {
                    run(h, act)
                }
            } else if key == VK_ESCAPE {
                with(|a| {
                    if a.drawer == Drawer::Closed {
                        a.show_panel(false)
                    } else {
                        a.open(a.drawer)
                    }
                })
            }
        }
        WM_DPICHANGED if l.0 != 0 => {
            let r = *(l.0 as *const RECT);
            let _ = SetWindowPos(
                h,
                None,
                r.left,
                r.top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
            with(|a| {
                let s = scale(h);
                if let Ok(c) = Canvas::new(ui::W, ui::H, s) {
                    a.canvas = c;
                    a.s = s;
                    let _ = a.paint();
                }
            })
        }
        WM_SETTINGCHANGE => with(|a| a.motion = motion()),
        WM_DESTROY => {
            tray::remove(h);
            PostQuitMessage(0)
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}
unsafe extern "system" fn overlay(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, msg, w, l)
}
/// Respects "Animation effects" in Windows accessibility settings.
unsafe fn motion() -> bool {
    let mut on = BOOL(1);
    let _ = SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        Some(&mut on as *mut _ as _),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    on.as_bool()
}
fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let demo = std::env::args().any(|a| a == "--demo");
        if let Some(h) = panel() {
            PostMessageW(Some(h), tray::RESTORE, WPARAM(0), LPARAM(0))?;
            if demo {
                PostMessageW(Some(h), DEMO, WPARAM(0), LPARAM(0))?
            }
            return Ok(());
        }
        for class in [PANEL, OVER] {
            let wc = WNDCLASSW {
                lpfnWndProc: if class == PANEL {
                    Some(proc)
                } else {
                    Some(overlay)
                },
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        let mut work = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut _ as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
        let s = GetDpiForSystem() as f32 / 96.;
        let h = window(
            PANEL,
            WINDOW_EX_STYLE(0),
            work.right - ((ui::W - ui::GAP) * s) as i32,
            work.top - (ui::GAP * s) as i32,
        )?;
        let hotkey = RegisterHotKey(
            Some(h),
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_PAUSE.0 as u32,
        )
        .is_ok();
        let mut a = Panel {
            h,
            canvas: Canvas::new(ui::W, ui::H, s)?,
            s,
            apps: Vec::new(),
            paused: false,
            hotkey,
            hidden: false,
            has_icon: false,
            icon_v4: false,
            motion: motion(),
            session: Session::Off,
            sign_in_again: same_sign_in(),
            notice: None,
            drawer: Drawer::Closed,
            choices: Vec::new(),
            scroll: 0.,
            height: 0.,
            goal: 0.,
            markers: Vec::new(),
            agents: Vec::new(),
            history: Vec::new(),
            count: 0,
            demo: None,
            zones: Vec::new(),
            hover: None,
            focus: None,
            down: None,
        };
        a.paint()?;
        STATE.with(|cell| *cell.borrow_mut() = Some(a));
        with(|a| a.register_icon());
        SetTimer(Some(h), 1, 250, None);
        if demo {
            PostMessageW(Some(h), DEMO, WPARAM(0), LPARAM(0))?
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        STATE.with(|a| a.borrow_mut().take());
        Ok(())
    }
}
