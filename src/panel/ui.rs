//! Layout and look of the panel. Each paint also records where the buttons are.
use super::{paint::Font::*, *};
use windows::Win32::Graphics::Gdi::*;

/// Transparent margin around the panel that holds its shadow.
const M: f32 = 14.;
const P: f32 = 296.;
pub const W: f32 = P + M * 2.;
pub const H: f32 = 800.;
const HEAD: f32 = 42.;
const NOTE: f32 = 32.;
const ROW: f32 = 48.;
const BAR: f32 = 40.;
const ITEM: f32 = 34.;
const LIST: f32 = ITEM * 7.;

const WHITE: u32 = 0xffffff;
const INK: u32 = 0x151a26;
const SOFT: u32 = 0x555d70;
const LINE: u32 = 0xe5e8ef;
const WASH: u32 = 0xf2f4f9;
const PRESS: u32 = 0xe5e9f2;
const BRAND: u32 = 0x2952e3;
const AMBER: u32 = 0xfff0cf;
const AMBER_INK: u32 = 0x7a4a00;
const ROSE: u32 = 0xfbe3e4;

pub struct Zone {
    r: [f32; 4],
    act: Act,
    hint: &'static str,
}
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Rest,
    Hover,
    Down,
}
impl Look {
    /// Background of a quiet button.
    fn quiet(self) -> Option<u32> {
        match self {
            Look::Rest => None,
            Look::Hover => Some(WASH),
            Look::Down => Some(PRESS),
        }
    }
    /// Background of the main button.
    fn main(self) -> u32 {
        match self {
            Look::Rest => BRAND,
            Look::Hover => 0x2347c9,
            Look::Down => 0x1c3aa8,
        }
    }
}
impl Panel {
    pub fn hit(&self, x: f32, y: f32) -> Option<Act> {
        // Later zones lie on top of earlier ones.
        self.zones
            .iter()
            .rev()
            .find(|z| x >= z.r[0] && x < z.r[0] + z.r[2] && y >= z.r[1] && y < z.r[1] + z.r[3])
            .map(|z| z.act)
    }
    pub unsafe fn point(&mut self, p: Option<(f32, f32)>) {
        let hover = p.and_then(|(x, y)| self.hit(x, y));
        if p.is_none() {
            self.down = None
        }
        if hover != self.hover {
            self.hover = hover;
            let _ = self.paint();
        }
    }
    pub unsafe fn next(&mut self, back: bool) {
        let n = self.zones.len();
        if n > 0 {
            self.focus = Some(match self.focus {
                Some(i) if back => (i + n - 1) % n,
                Some(i) => (i + 1) % n,
                None if back => n - 1,
                None => 0,
            });
            let _ = self.paint();
        }
    }
    pub fn focused(&self) -> Option<Act> {
        self.focus.and_then(|i| self.zones.get(i)).map(|z| z.act)
    }
    fn zone(&mut self, r: [f32; 4], act: Act, hint: &'static str) -> Look {
        self.zones.push(Zone { r, act, hint });
        match self.hover == Some(act) {
            true if self.down == Some(act) => Look::Down,
            true => Look::Hover,
            false => Look::Rest,
        }
    }
    fn content(&self) -> f32 {
        let list = |n: usize| (n.max(1) as f32 * ITEM).min(LIST) + 10.;
        match self.drawer {
            Drawer::Closed => 0.,
            Drawer::Windows => list(self.choices.len()),
            Drawer::History => list(self.history.len()),
            Drawer::Setup => 122.,
        }
    }
    pub unsafe fn paint(&mut self) -> Result<()> {
        let rows = self.apps.len() as f32 * ROW;
        let note = if self.notice.is_some() { NOTE } else { 0. };
        self.goal = HEAD + note + rows + BAR + self.content();
        let d = self.goal - self.height;
        self.height = if self.height == 0. || !self.motion || d.abs() < 1. {
            self.goal
        } else {
            self.height + d * 0.28
        };
        if self.hidden {
            self.height = self.goal;
            return Ok(());
        }
        self.zones.clear();
        let h = self.height;
        // Drawing needs only the canvas, recording buttons needs the rest of the state.
        // The canvas is replaced in one place, never during a paint.
        let c: *const Canvas = &self.canvas;
        let c = &*c;
        c.begin();
        for i in 1..12 {
            let d = i as f32;
            let (x, y) = (M - d, M + 2. - d);
            c.fill(x, y, P + d * 2., h + d * 2., 13. + d, 0x0a1224, 0.016);
        }
        c.fill(M - 1., M - 1., P + 2., h + 2., 14., 0xcfd4df, 1.);
        c.fill(M, M, P, h, 13., WHITE, 1.);
        c.clip(M, M, P, h);
        self.header(c)?;
        let mut y = M + HEAD;
        if let Some((text, bad, _)) = &self.notice {
            let (bg, fg) = if *bad { (ROSE, 0x8f1820) } else { (WASH, INK) };
            c.fill(M + 8., y, P - 16., NOTE - 6., 7., bg, 1.);
            c.text(M + 18., y + 13., P - 36., Text, 12., fg, text);
            y += NOTE;
        }
        for i in 0..self.apps.len() {
            self.row(c, i, y)?;
            y += ROW;
        }
        self.bar(c, y);
        y += BAR;
        if self.drawer != Drawer::Closed {
            c.fill(M + 12., y, P - 24., 1., 0., LINE, 1.);
        }
        match self.drawer {
            Drawer::Closed => (),
            Drawer::Windows => self.windows(c, y + 5.),
            Drawer::History => self.actions(c, y + 5.)?,
            Drawer::Setup => self.setup(c, y + 10.),
        }
        if let Some(z) = self.focus.and_then(|i| self.zones.get(i)) {
            let [x, y, w, h] = z.r;
            c.stroke(x + 1., y + 1., w - 2., h - 2., 7., BRAND, 2.);
        }
        c.unclip();
        let r = rect(self.h);
        let mut p = POINT {
            x: r.left,
            y: r.top,
        };
        if self.drawer != Drawer::Closed && self.goal > self.height {
            // Growing downwards must not push the list off the screen.
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(monitor, &mut info);
            let work = info.rcWork;
            let bottom = p.y + ((M + self.goal + 8.) * self.s) as i32;
            if bottom > work.bottom {
                p.y = (p.y + work.bottom - bottom).max(work.top - (M * self.s) as i32);
            }
        }
        c.show(self.h, p, 255)
    }
    unsafe fn header(&mut self, c: &Canvas) -> Result<()> {
        let y = M + HEAD / 2.;
        let amber = self.paused;
        if amber {
            c.fill(M, M, P, HEAD + 10., 13., AMBER, 1.);
            c.fill(M, M + HEAD - 4., P, 16., 0., WHITE, 1.);
        }
        // The mark: your hand and the other one.
        c.pointer(M + 15., M + 12., 15., false, INK, 1., 0.)?;
        c.pointer(M + 33., M + 21., 10.5, true, BRAND, 1., 0.)?;
        let mut buttons = vec![(Act::Close, "\u{e8bb}", 10., tr("Завершить", "Quit"))];
        if self.has_icon {
            let hint = tr("Скрыть в трей", "Hide to tray");
            buttons.push((Act::Hide, "\u{e921}", 10., hint));
        }
        let hint = tr("История", "History");
        buttons.push((Act::History, "\u{e81c}", 14., hint));
        if !self.apps.is_empty() {
            buttons.push(match (amber, self.hotkey) {
                (true, _) => (Act::Pause, "\u{e768}", 13., tr("Продолжить", "Resume")),
                (_, true) => (Act::Pause, "\u{e769}", 13., "Ctrl+Alt+Pause"),
                _ => (Act::Pause, "\u{e769}", 13., tr("Пауза", "Pause")),
            });
        }
        let mut x = M + P - 8.;
        for (act, icon, size, hint) in buttons {
            x -= 28.;
            let look = self.zone([x, y - 14., 28., 28.], act, hint);
            let on = act == Act::History && self.drawer == Drawer::History;
            let close = act == Act::Close && look != Look::Rest;
            let bg = match look.quiet() {
                Some(_) if close => Some(ROSE),
                _ if act == Act::Pause && amber => Some(0xffdc93),
                Some(_) if amber => Some(0xffe3a8),
                None if on => Some(PRESS),
                other => other,
            };
            if let Some(bg) = bg {
                c.fill(x + 1., y - 13., 26., 26., 7., bg, 1.);
            }
            let fg = match () {
                _ if close => RED,
                _ if amber => AMBER_INK,
                _ if on => BRAND,
                _ => SOFT,
            };
            c.glyph(x + 14., y, size, fg, icon);
        }
        // Icon buttons have no captions, so the title names the one under the pointer.
        let pointed = self.hover.or(self.focused());
        let hint = self
            .zones
            .iter()
            .find(|z| Some(z.act) == pointed)
            .map(|z| z.hint);
        let ink = if amber { AMBER_INK } else { INK };
        let (text, font, size) = match hint {
            Some(t) => (t, Text, 12.),
            None if amber => (tr("Пауза", "Paused"), Bold, 14.),
            None => ("Offhand", Bold, 14.),
        };
        c.text(M + 44., y, x - M - 48., font, size, ink, text);
        Ok(())
    }
    unsafe fn row(&mut self, c: &Canvas, i: usize, y: f32) -> Result<()> {
        let key = Self::key(&self.apps[i]);
        let session = key == SESSION_KEY;
        let look = self.zone([M + 6., y, P - 12., ROW - 2.], Act::Show(key), "");
        let mine = |a: Option<Act>| matches!(a, Some(Act::Show(k) | Act::Remove(k)) if k == key);
        let over = mine(self.hover) || mine(self.focused());
        if over {
            let bg = if look == Look::Down { PRESS } else { WASH };
            c.fill(M + 6., y, P - 12., ROW - 2., 8., bg, 1.);
        }
        let x = M + P - 24.;
        let mid = y + (ROW - 2.) / 2.;
        let cross = self.zone([x - 7., mid - 14., 26., 28.], Act::Remove(key), "");
        let a = &self.apps[i];
        let dim = if self.paused || (session && self.session != Session::Ready) {
            0.45
        } else {
            1.
        };
        match &a.icon {
            Some(icon) => c.image(icon, M + 14., mid - 12., 24., dim),
            None => {
                c.fill(M + 14., mid - 12., 24., 24., 6., 0xe4eaff, 1.);
                c.glyph(M + 26., mid, 14., BRAND, "\u{e7f4}");
            }
        }
        if over {
            let hot = cross != Look::Rest;
            if hot {
                c.fill(x - 4., mid - 10., 20., 20., 6., ROSE, 1.);
            }
            c.glyph(x + 6., mid, 9., if hot { RED } else { SOFT }, "\u{e8bb}");
        }
        // A tiny model of the window with the agents' pointers in it.
        let k = (50. / a.size.0 as f32).min(32. / a.size.1 as f32);
        let w = (a.size.0 as f32 * k).max(16.);
        let h = (a.size.1 as f32 * k).max(14.);
        let (mx, my) = (M + P - 36. - w, mid - h / 2.);
        let live = a.traces.iter().rev().find(|t| t.live());
        let edge = live.map_or(0xc3c9d6, |t| if t.error { RED } else { t.color });
        c.fill(mx, my, w, h, 3.5, if over { WHITE } else { WASH }, 1.);
        c.fill(mx + 1., my + 1., w - 2., 4., 2., 0xdde2ec, 1.);
        c.stroke(mx + 0.5, my + 0.5, w - 1., h - 1., 3.5, edge, 1.);
        for t in &a.traces {
            let Some(to) = t.to else { continue };
            let s = t.at.elapsed().as_secs_f32();
            let f = if self.motion {
                1. - (1. - s / 0.3).clamp(0., 1.).powi(3)
            } else {
                1.
            };
            let px = mx + w * (t.from.0 + (to.0 - t.from.0) * f);
            let py = my + h * (t.from.1 + (to.1 - t.from.1) * f);
            let on = t.live();
            let color = if t.error { RED } else { t.color };
            if on && s < 0.9 && self.motion {
                let f = ((s - 0.3) / 0.6).clamp(0., 1.);
                c.ring(px, py, 2. + f * 9., color, (1. - f) * 0.8);
            }
            c.pointer(px, py, 10., true, color, if on { 1. } else { 0.4 }, 1.2)?;
        }
        let left = M + 48.;
        let room = mx - left - 10.;
        c.text(left, mid - 8.5, room, Bold, 13., INK, &a.name);
        let Some(t) = live else {
            let state = if self.session == Session::Starting {
                tr("Запускается…", "Starting…")
            } else {
                tr("Готова к работе", "Ready")
            };
            let text = if session { state } else { &a.title };
            c.text(left, mid + 8.5, room, Text, 11.5, SOFT, text);
            return Ok(());
        };
        let more = a.traces.iter().filter(|t| t.live()).count() - 1;
        let who = if more > 0 {
            format!("{} +{more}", t.agent)
        } else {
            t.agent.clone()
        };
        let color = if t.error { RED } else { t.color };
        let name = c.width(Bold, 11.5, &who).min(room * 0.6);
        c.text(left, mid + 8.5, name + 1., Bold, 11.5, color, &who);
        let verb = if t.error {
            tr("Ошибка", "Error")
        } else {
            t.verb
        };
        let text = if t.label.is_empty() {
            verb.to_owned()
        } else {
            format!("{verb}: {}", t.label)
        };
        let x = left + name + 5.;
        c.text(x, mid + 8.5, room - name - 5., Text, 11.5, SOFT, &text);
        Ok(())
    }
    unsafe fn bar(&mut self, c: &Canvas, y: f32) {
        let mid = y + BAR / 2. - 2.;
        let open = self.drawer == Drawer::Windows;
        let text = if open {
            tr("Готово", "Done")
        } else if self.apps.is_empty() {
            tr("Выбрать окна", "Choose windows")
        } else {
            tr("Добавить", "Add")
        };
        let main = self.apps.is_empty() || open;
        let w = c.width(Bold, 12.5, text) + 38.;
        let look = self.zone([M + 8., mid - 15., w, 30.], Act::Pick, "");
        let bg = if main {
            Some(look.main())
        } else {
            look.quiet()
        };
        if let Some(bg) = bg {
            c.fill(M + 8., mid - 15., w, 30., 8., bg, 1.);
        }
        let fg = if main { WHITE } else { BRAND };
        let icon = if open { "\u{e73e}" } else { "\u{e710}" };
        c.glyph(M + 22., mid, 12., fg, icon);
        c.text(M + 34., mid, w, Bold, 12.5, fg, text);
        let mut x = M + P - 8.;
        for (act, icon, text) in [
            (Act::Demo, "\u{e768}", tr("Демо", "Demo")),
            (Act::Session, "\u{e7f4}", tr("Сессия", "Session")),
        ] {
            let w = c.width(Text, 12.5, text) + 34.;
            x -= w;
            let look = self.zone([x, mid - 15., w, 30.], act, "");
            if let Some(bg) = look.quiet() {
                c.fill(x, mid - 15., w, 30., 8., bg, 1.);
            }
            let on = act == Act::Session
                && (self.session != Session::Off || self.drawer == Drawer::Setup);
            let fg = if on { BRAND } else { SOFT };
            c.glyph(x + 14., mid, 12., fg, icon);
            c.text(x + 25., mid, w, Text, 12.5, fg, text);
        }
    }
    /// Starts a clipped, scrolled list and returns the top of each visible line.
    unsafe fn list(&mut self, c: &Canvas, y: f32, count: usize) -> Vec<(usize, f32)> {
        let full = count as f32 * ITEM;
        let max = (full - LIST).max(0.);
        self.scroll = self.scroll.clamp(0., max);
        c.clip(M, y, P, LIST.min(full));
        if max > 0. {
            let h = LIST * LIST / full;
            let top = y + (LIST - h) * self.scroll / max;
            c.fill(M + P - 6., top, 3., h, 1.5, 0xc3c9d6, 1.);
        }
        (0..count)
            .map(|i| (i, y + i as f32 * ITEM - self.scroll))
            .filter(|(_, top)| top + ITEM > y && *top < y + LIST)
            .collect()
    }
    unsafe fn windows(&mut self, c: &Canvas, y: f32) {
        if self.choices.is_empty() {
            let t = tr("Открытых окон нет", "No open windows");
            c.text(M + 16., y + ITEM / 2., P - 32., Text, 12.5, SOFT, t);
            return;
        }
        for (i, top) in self.list(c, y, self.choices.len()) {
            let key = self.choices[i].h.0 as usize;
            let (from, to) = (top.max(y), (top + ITEM).min(y + LIST));
            let look = self.zone([M + 6., from, P - 16., to - from], Act::Choose(key), "");
            if let Some(bg) = look.quiet() {
                c.fill(M + 6., top + 1., P - 16., ITEM - 2., 7., bg, 1.);
            }
            let mid = top + ITEM / 2.;
            let item = &self.choices[i];
            if let Some(icon) = &item.icon {
                c.image(icon, M + 15., mid - 9., 18., 1.);
            }
            let name = c.width(Bold, 12.5, &item.name).min(120.);
            c.text(M + 42., mid, name + 1., Bold, 12.5, INK, &item.name);
            if item.title != item.name {
                let x = M + 50. + name;
                c.text(x, mid, M + P - 46. - x, Text, 12., SOFT, &item.title);
            }
            let x = M + P - 38.;
            if self.apps.iter().any(|a| Self::key(a) == key) {
                c.fill(x, mid - 9., 18., 18., 5., BRAND, 1.);
                c.glyph(x + 9., mid, 10., WHITE, "\u{e73e}");
            } else {
                c.stroke(x + 0.7, mid - 8.3, 16.6, 16.6, 4.5, 0x8fa099, 1.3);
            }
        }
        c.unclip();
    }
    unsafe fn actions(&mut self, c: &Canvas, y: f32) -> Result<()> {
        let count = self.history.len();
        if count == 0 {
            let t = tr(
                "Здесь появятся действия агентов",
                "Agent actions will appear here",
            );
            c.text(M + 16., y + ITEM / 2., P - 32., Text, 12.5, SOFT, t);
            return Ok(());
        }
        for (i, top) in self.list(c, y, count) {
            let mid = top + ITEM / 2.;
            let i = count - 1 - i;
            let (n, undone) = (self.history[i].n, self.history[i].undone);
            let mut right = M + P - 14.;
            if undone {
                let t = tr("Отменено", "Undone");
                let w = c.width(Text, 12., t);
                right -= w;
                c.text(right, mid, w + 2., Text, 12., SOFT, t);
            } else if self.history[i].undo.is_object() {
                let t = tr("Отменить", "Undo");
                let w = c.width(Bold, 12., t) + 16.;
                right -= w;
                let (from, to) = ((mid - 13.).max(y), (mid + 13.).min(y + LIST));
                let look = self.zone([right, from, w, to - from], Act::Undo(n), "");
                let bg = if look == Look::Rest { WASH } else { PRESS };
                c.fill(right, mid - 13., w, 26., 7., bg, 1.);
                c.text(right + 8., mid, w, Bold, 12., BRAND, t);
            }
            let e = &self.history[i];
            c.text(M + 14., mid, 40., Text, 11.5, SOFT, &e.time);
            let color = if e.error { RED } else { e.color };
            c.pointer(M + 60., mid - 5., 10., true, color, 1., 0.)?;
            let name = c.width(Bold, 12., &e.agent).min(70.);
            c.text(M + 66., mid, name + 1., Bold, 12., color, &e.agent);
            let what = if e.error {
                format!("{}: {}", tr("Ошибка", "Error"), verb(&e.op))
            } else {
                verb(&e.op).to_owned()
            };
            let text = if e.label.is_empty() {
                format!("{what}, {}", e.place)
            } else {
                format!("{what}: {}", e.label)
            };
            let x = M + 72. + name;
            c.text(x, mid, right - x - 8., Text, 12., INK, &text);
        }
        c.unclip();
        Ok(())
    }
    unsafe fn setup(&mut self, c: &Canvas, y: f32) {
        let head = tr(
            "Второй рабочий стол для агента",
            "A second desktop for the agent",
        );
        c.text(M + 16., y + 10., P - 32., Bold, 13., INK, head);
        let lines = [
            tr(
                "Со своей мышью и клавиатурой. Нужны",
                "With its own mouse and keyboard. Needs Windows",
            ),
            tr(
                "Windows Pro и согласие администратора.",
                "Pro and administrator consent, once.",
            ),
        ];
        for (i, t) in lines.iter().enumerate() {
            let y = y + 32. + i as f32 * 17.;
            c.text(M + 16., y, P - 24., Text, 12., SOFT, t);
        }
        let t = tr("Включить", "Enable");
        let w = c.width(Bold, 12.5, t) + 28.;
        let look = self.zone([M + 16., y + 66., w, 30.], Act::Enable, "");
        c.fill(M + 16., y + 66., w, 30., 8., look.main(), 1.);
        c.text(M + 30., y + 81., w, Bold, 12.5, WHITE, t);
    }
}
