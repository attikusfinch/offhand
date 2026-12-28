//! Layout and look of the panel. Each paint also records where the buttons are.
use super::{
    paint::{Font::*, Mark},
    *,
};
use windows::Win32::Graphics::Gdi::*;

/// Transparent margin around the panel that holds its shadow.
const M: f32 = 24.;
/// The part of the margin that may leave the screen when the panel stands in its corner.
pub const GAP: f32 = 10.;
const P: f32 = 308.;
pub const W: f32 = P + M * 2.;
pub const H: f32 = 1040.;
const RADIUS: f32 = 22.;
const HEAD: f32 = 52.;
const NOTE: f32 = 40.;
const ROW: f32 = 64.;
const BAR: f32 = 58.;
/// The title of a list.
const CAP: f32 = 34.;
/// The pause button under the main one.
const STEP: f32 = 46.;
const ITEM: f32 = 46.;
const LIST: f32 = ITEM * 5.5;
const HERO: f32 = 254.;
/// The line about the separate desktop.
const DESK: f32 = 60.;

const WHITE: u32 = 0xffffff;
const INK: u32 = 0x16171a;
const SOFT: u32 = 0x5f636d;
const PALE: u32 = 0xc4c7cf;
const WASH: u32 = 0xf4f4f6;
const PRESS: u32 = 0xe9e9ed;
const BRAND: u32 = 0xf04c6c;
const AMBER: u32 = 0xffe7ad;
const AMBER_INK: u32 = 0x6b4300;
const ROSE: u32 = 0xffe4e5;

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
    /// Background of a quiet button, a row or an icon.
    fn quiet(self) -> Option<u32> {
        match self {
            Look::Rest => None,
            Look::Hover => Some(WASH),
            Look::Down => Some(PRESS),
        }
    }
    /// Background of a button with a body.
    fn solid(self) -> u32 {
        match self {
            Look::Rest => WASH,
            Look::Hover => PRESS,
            Look::Down => 0xdededf,
        }
    }
    /// Background of the main button.
    fn main(self) -> u32 {
        match self {
            Look::Rest => INK,
            Look::Hover => 0x33353b,
            Look::Down => 0x000000,
        }
    }
}
/// The part of the screen that windows may use.
unsafe fn work(h: HWND) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info);
    info.rcWork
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
        let list = |n: usize| (n.max(1) as f32 * ITEM).min(self.room()) + CAP + 12.;
        match self.drawer {
            Drawer::Closed if self.apps.is_empty() => HERO + self.desk_height(),
            Drawer::Closed => self.desk_height(),
            Drawer::Windows => list(self.choices.len()),
            Drawer::History => list(self.history.len()),
            Drawer::Setup if self.sign_in_again => 136.,
            Drawer::Setup => 228.,
        }
    }
    /// Everything except the drawer.
    fn frame(&self) -> f32 {
        let note = if self.notice.is_some() { NOTE } else { 0. };
        HEAD + note + self.rows() as f32 * ROW + self.bar_height()
    }
    /// The list of windows to choose from already shows the chosen ones, so they step aside.
    /// This also keeps the list still while the user flips the switches.
    fn rows(&self) -> usize {
        if self.drawer == Drawer::Windows {
            0
        } else {
            self.apps.len()
        }
    }
    fn bar_height(&self) -> f32 {
        match (self.bare(), self.apps.is_empty()) {
            (true, _) => 0.,
            (_, true) => BAR,
            _ => BAR + STEP,
        }
    }
    /// Height of a long list. It gives way when many windows already fill the screen.
    fn room(&self) -> f32 {
        let r = unsafe { work(self.h) };
        let most = ((r.bottom - r.top) as f32 / self.s - 16.).min(H - M * 2.);
        (most - self.frame() - CAP - 12.).clamp(ITEM * 1.5, LIST)
    }
    fn desk_height(&self) -> f32 {
        if self.session == Session::Off {
            DESK
        } else {
            0.
        }
    }
    /// The bar is not needed while the welcome screen has the only button.
    fn bare(&self) -> bool {
        self.apps.is_empty() && self.drawer == Drawer::Closed
    }
    pub unsafe fn paint(&mut self) -> Result<()> {
        self.goal = self.frame() + self.content();
        let d = self.goal - self.height;
        self.height = if self.height == 0. || !self.motion || d.abs() < 1. {
            self.goal
        } else {
            self.height + d * 0.24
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
        // A wide faint shadow for height and a narrow one for contact.
        for i in 1..22 {
            let d = i as f32;
            let a = 0.011 * (1. - d / 22.).powf(1.4);
            let y = M + 4. - d * 0.86;
            c.fill(M - d, y, P + d * 2., h + d * 1.8, RADIUS + d, 0x0a1224, a);
        }
        c.fill(
            M - 0.8,
            M - 0.4,
            P + 1.6,
            h + 1.6,
            RADIUS + 0.8,
            0x0a1224,
            0.13,
        );
        c.fill(M, M, P, h, RADIUS, WHITE, 1.);
        c.clip(M, M, P, h);
        self.header(c)?;
        let mut y = M + HEAD;
        if let Some((text, bad, _)) = &self.notice {
            let (bg, fg) = if *bad { (ROSE, 0x8f1820) } else { (WASH, INK) };
            c.fill(M + 12., y, P - 24., NOTE - 8., 12., bg, 1.);
            c.text(M + 24., y + 16., P - 48., Text, 12.5, fg, text);
            y += NOTE;
        }
        for i in 0..self.rows() {
            self.row(c, i, y)?;
            y += ROW;
        }
        match self.drawer {
            Drawer::Closed => {
                if self.bare() {
                    self.hero(c, y)?;
                    y += HERO;
                }
                if self.session == Session::Off {
                    self.desk(c, y);
                }
            }
            Drawer::Windows => {
                let n = self.apps.len();
                let count = if n == 0 {
                    String::new()
                } else {
                    format!("{}: {n}", tr("Выбрано", "Chosen"))
                };
                self.caption(c, y, tr("Окна для агента", "Windows for the agent"), &count);
                self.windows(c, y + CAP + 4.)
            }
            Drawer::History => {
                if self.rows() > 0 {
                    c.fill(M + 18., y + 1., P - 36., 1., 0., PRESS, 1.);
                }
                self.caption(c, y + 2., tr("История действий", "Action history"), "");
                self.actions(c, y + CAP + 4.)?
            }
            Drawer::Setup => self.setup(c, y + 4.),
        }
        if !self.bare() {
            // The bar rides on the lower edge while the panel grows.
            self.bar(c, M + h - self.bar_height());
        }
        if let Some(z) = self.focus.and_then(|i| self.zones.get(i)) {
            let [x, y, w, h] = z.r;
            c.stroke(
                x + 1.,
                y + 1.,
                w - 2.,
                h - 2.,
                (h / 2.).min(15.),
                INK,
                2.,
                1.,
            );
        }
        c.unclip();
        let r = rect(self.h);
        let mut p = POINT {
            x: r.left,
            y: r.top,
        };
        if self.drawer != Drawer::Closed && self.goal > self.height {
            // Growing downwards must not push the list off the screen.
            let work = work(self.h);
            let bottom = p.y + ((M + self.goal + 8.) * self.s) as i32;
            if bottom > work.bottom {
                p.y = (p.y + work.bottom - bottom).max(work.top - (M * self.s) as i32);
            }
        }
        c.show(self.h, p, 255)
    }
    unsafe fn header(&mut self, c: &Canvas) -> Result<()> {
        let y = M + HEAD / 2.;
        c.buddy(M + 29., y, 27., BRAND, 1., 0.)?;
        let mut buttons = vec![(Act::Close, Mark::Close, 17., tr("Завершить", "Quit"))];
        if self.has_icon {
            let hint = tr("Скрыть в трей", "Hide to tray");
            buttons.push((Act::Hide, Mark::Minus, 17., hint));
        }
        if !self.history.is_empty() || self.drawer == Drawer::History {
            let hint = tr("История действий", "Action history");
            buttons.push((Act::History, Mark::History, 16., hint));
        }
        let mut x = M + P - 10.;
        for (act, icon, size, hint) in buttons {
            x -= 31.;
            let look = self.zone([x, y - 15., 30., 30.], act, hint);
            let on = act == Act::History && self.drawer == Drawer::History;
            let close = act == Act::Close && look != Look::Rest;
            let bg = if close { Some(ROSE) } else { look.quiet() };
            if let Some(bg) = bg.or(on.then_some(WASH)) {
                c.fill(x, y - 15., 30., 30., 10., bg, 1.);
            }
            let fg = match () {
                _ if close => RED,
                _ if on => INK,
                _ => SOFT,
            };
            c.mark(x + 15., y, size, fg, icon);
        }
        // Icon buttons have no captions, so the title names the one under the pointer.
        let pointed = self.hover.or(self.focused());
        let hint = self
            .zones
            .iter()
            .find(|z| Some(z.act) == pointed && !z.hint.is_empty())
            .map(|z| z.hint);
        let (text, font, size, ink) = match hint {
            Some(t) => (t, Text, 12.5, SOFT),
            None => ("Offhand", Bold, 15., INK),
        };
        c.text(M + 49., y, x - M - 54., font, size, ink, text);
        Ok(())
    }
    /// The first thing a new user sees: whose pointer is whose, and one button.
    unsafe fn hero(&mut self, c: &Canvas, y: f32) -> Result<()> {
        let (x, top) = (M + 14., y + 2.);
        c.fill(x, top, P - 28., 118., 16., WASH, 1.);
        let (x, top) = (x + 18., top + 18.);
        c.fill(x - 1., top, 170., 101., 12., 0x0a1224, 0.05);
        c.fill(x, top, 168., 100., 12., WHITE, 1.);
        for i in 0..3 {
            c.fill(x + 12. + i as f32 * 9., top + 11., 5., 5., 2.5, PALE, 1.);
        }
        c.fill(x + 12., top + 30., 104., 6., 3., PRESS, 1.);
        c.fill(x + 12., top + 43., 72., 6., 3., PRESS, 1.);
        c.fill(x + 12., top + 64., 58., 18., 9., PRESS, 1.);
        c.fill(x - 18., top + 100., P - 28., 14., 0., WHITE, 1.);
        c.buddy(x + 84., top + 70., 40., BRAND, 1., 0.)?;
        c.buddy(x + 134., top + 36., 30., COLORS[0], 1., 0.)?;
        c.pointer(x + 194., top + 22., 23., false, INK, 1., 0.)?;
        let you = tr("Вы", "You");
        let w = c.width(Bold, 11.5, you) + 16.;
        c.fill(x + 204., top + 48., w, 21., 10.5, INK, 1.);
        c.text(x + 212., top + 58.5, w, Bold, 11.5, WHITE, you);
        let title = tr("Дайте агенту окно", "Give your agent a window");
        c.text(M + 22., y + 141., P - 44., Bold, 16.5, INK, title);
        let about = [
            tr("Он поработает в нём сам,", "It works there on its own,"),
            tr("а мышь останется у вас.", "and your mouse stays with you."),
        ];
        for (i, t) in about.iter().enumerate() {
            let y = y + 162. + i as f32 * 17.;
            c.text(M + 22., y, P - 44., Text, 12.5, SOFT, t);
        }
        let r = [M + 14., y + HERO - 56., P - 28., 42.];
        let look = self.zone(r, Act::Pick, "");
        c.fill(r[0], r[1], r[2], r[3], 21., look.main(), 1.);
        let t = tr("Выбрать окно", "Choose a window");
        let w = c.width(Bold, 13.5, t);
        c.text(M + (P - w) / 2., r[1] + 21., w + 4., Bold, 13.5, WHITE, t);
        Ok(())
    }
    unsafe fn row(&mut self, c: &Canvas, i: usize, y: f32) -> Result<()> {
        let key = Self::key(&self.apps[i]);
        let session = key == SESSION_KEY;
        let r = [M + 8., y, P - 16., ROW - 2.];
        let look = self.zone(r, Act::Show(key), "");
        let mine = |a: Option<Act>| matches!(a, Some(Act::Show(k) | Act::Remove(k)) if k == key);
        let over = mine(self.hover) || mine(self.focused());
        if over {
            let bg = if look == Look::Down { PRESS } else { WASH };
            c.fill(r[0], r[1], r[2], r[3], 15., bg, 1.);
        }
        let mid = y + (ROW - 2.) / 2.;
        let a = &self.apps[i];
        let dim = if self.paused || (session && self.session != Session::Ready) {
            0.45
        } else {
            1.
        };
        match &a.icon {
            Some(icon) => c.image(icon, M + 18., mid - 17., 34., dim),
            None => {
                c.fill(M + 18., mid - 17., 34., 34., 11., PRESS, 1.);
                c.mark(M + 35., mid, 18., INK, Mark::Screen);
            }
        }
        // A tiny model of the window with the agents' pointers in it.
        let k = (58. / a.size.0 as f32).min(38. / a.size.1 as f32);
        let w = (a.size.0 as f32 * k).max(20.);
        let h = (a.size.1 as f32 * k).max(18.);
        let (mx, my) = (M + P - 18. - w, mid - h / 2.);
        let live = a.traces.iter().rev().find(|t| t.live());
        let edge = live.map_or(PALE, |t| if t.error { RED } else { t.color });
        c.fill(mx, my, w, h, 8., if over { WHITE } else { WASH }, 1.);
        c.stroke(mx + 0.6, my + 0.6, w - 1.2, h - 1.2, 7.4, edge, 1.2, 1.);
        c.fill(mx + 5., my + 5., (w * 0.3).min(16.), 2., 1., PALE, 1.);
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
                c.ring(px, py, 2. + f * 10., color, (1. - f) * 0.8);
            }
            c.pointer(px, py, 11.5, true, color, if on { 1. } else { 0.4 }, 1.3)?;
        }
        let left = M + 67.;
        let room = mx - left - 10.;
        c.text(left, mid - 9., room, Bold, 13.5, INK, &a.name);
        let y = mid + 9.5;
        if let Some(t) = live {
            let more = a.traces.iter().filter(|t| t.live()).count() - 1;
            let who = if more > 0 {
                format!("{} +{more}", t.agent)
            } else {
                t.agent.clone()
            };
            let color = if t.error { RED } else { t.color };
            let name = c.width(Bold, 12., &who).min(room * 0.6);
            c.text(left, y, name + 1., Bold, 12., color, &who);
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
            c.text(
                left + name + 5.,
                y,
                room - name - 5.,
                Text,
                12.,
                SOFT,
                &text,
            );
        } else {
            let text = match (session, self.session) {
                (true, Session::Starting) => tr("Запускается…", "Starting…"),
                (true, _) => tr("Готов к работе", "Ready"),
                _ => &a.title,
            };
            c.text(left, y, room, Text, 12., SOFT, text);
        }
        // Who is here: the last agent sits on the corner of the icon.
        if let (Some(t), false) = (live, over) {
            let color = if t.error { RED } else { t.color };
            c.buddy(M + 50., mid + 14., 21., color, 1., 2.)?;
        }
        // Removal hides on the icon until the pointer comes near.
        let r = [M + 14., mid - 21., 42., 42.];
        let hint = tr("Закрыть доступ", "Close access");
        let hot = self.zone(r, Act::Remove(key), hint);
        if over {
            let (cx, cy) = (M + 50., mid - 15.);
            let hot = hot != Look::Rest;
            c.fill(cx - 10., cy - 10., 20., 20., 10., WHITE, 1.);
            c.fill(
                cx - 8.5,
                cy - 8.5,
                17.,
                17.,
                8.5,
                if hot { RED } else { INK },
                1.,
            );
            c.mark(cx, cy, 12., WHITE, Mark::Close);
        }
        Ok(())
    }
    /// Two things a person does here: gives a window, and stops everything.
    unsafe fn bar(&mut self, c: &Canvas, y: f32) {
        let mid = y + BAR / 2. - 2.;
        let (act, icon, text) = match self.drawer {
            Drawer::Windows => (Act::Pick, Mark::Check, tr("Готово", "Done")),
            Drawer::Closed => (Act::Pick, Mark::Plus, tr("Добавить окно", "Add a window")),
            Drawer::History => (Act::History, Mark::Up, tr("Свернуть", "Collapse")),
            Drawer::Setup => (Act::Setup, Mark::Back, tr("Назад", "Back")),
        };
        let look = self.zone(Self::wide(mid), act, "");
        let (bg, fg) = if self.drawer == Drawer::Windows {
            (look.main(), WHITE)
        } else {
            (look.solid(), INK)
        };
        Self::button(c, mid, bg, fg, icon, text);
        if self.apps.is_empty() {
            return;
        }
        let mid = mid + STEP;
        let (icon, text) = if self.paused {
            (Mark::Play, tr("Продолжить", "Resume"))
        } else {
            (Mark::Pause, tr("Пауза", "Pause"))
        };
        let hint = if self.hotkey { "Ctrl+Alt+Pause" } else { "" };
        let look = self.zone(Self::wide(mid), Act::Pause, hint);
        let (bg, fg) = match (self.paused, look) {
            (true, Look::Rest) => (AMBER, AMBER_INK),
            (true, _) => (0xffdb87, AMBER_INK),
            (false, look) => (look.solid(), INK),
        };
        Self::button(c, mid, bg, fg, icon, text);
    }
    fn wide(mid: f32) -> [f32; 4] {
        [M + 14., mid - 19., P - 28., 38.]
    }
    unsafe fn button(c: &Canvas, mid: f32, bg: u32, fg: u32, icon: Mark, text: &str) {
        let r = Self::wide(mid);
        c.fill(r[0], r[1], r[2], r[3], 19., bg, 1.);
        let w = c.width(Bold, 13., text);
        let x = r[0] + (r[2] - w - 22.) / 2.;
        c.mark(x + 7., mid, 16., fg, icon);
        c.text(x + 22., mid, w + 4., Bold, 13., fg, text);
    }
    unsafe fn caption(&self, c: &Canvas, y: f32, title: &str, count: &str) {
        let mid = y + CAP / 2. + 1.;
        let w = c.width(Text, 12., count);
        c.text(M + 18., mid, P - 48. - w, Bold, 13.5, INK, title);
        c.text(M + P - 20. - w, mid, w + 2., Text, 12., SOFT, count);
    }
    /// Starts a clipped, scrolled list and returns the top of each visible line.
    unsafe fn list(&mut self, c: &Canvas, y: f32, count: usize) -> Vec<(usize, f32)> {
        let full = count as f32 * ITEM;
        let room = self.room();
        let max = (full - room).max(0.);
        self.scroll = self.scroll.clamp(0., max);
        c.clip(M, y, P, room.min(full));
        if max > 0. {
            let h = room * room / full;
            let top = y + (room - h) * self.scroll / max;
            c.fill(M + P - 7., top, 3., h, 1.5, PALE, 1.);
        }
        (0..count)
            .map(|i| (i, y + i as f32 * ITEM - self.scroll))
            .filter(|(_, top)| top + ITEM > y && *top < y + room)
            .collect()
    }
    unsafe fn windows(&mut self, c: &Canvas, y: f32) {
        if self.choices.is_empty() {
            let t = tr("Открытых окон нет", "No open windows");
            c.text(M + 22., y + ITEM / 2., P - 44., Text, 12.5, SOFT, t);
            return;
        }
        let end = y + self.room();
        for (i, top) in self.list(c, y, self.choices.len()) {
            let key = self.choices[i].h.0 as usize;
            let (from, to) = (top.max(y), (top + ITEM).min(end));
            let r = [M + 8., from, P - 20., to - from];
            let look = self.zone(r, Act::Choose(key), "");
            if let Some(bg) = look.quiet() {
                c.fill(M + 8., top + 1., P - 20., ITEM - 2., 13., bg, 1.);
            }
            let mid = top + ITEM / 2.;
            let item = &self.choices[i];
            if let Some(icon) = &item.icon {
                c.image(icon, M + 18., mid - 13., 26., 1.);
            }
            let room = P - 120.;
            if item.title == item.name || item.title.is_empty() {
                c.text(M + 55., mid, room, Bold, 13., INK, &item.name);
            } else {
                c.text(M + 55., mid - 7.5, room, Bold, 12.5, INK, &item.name);
                c.text(M + 55., mid + 8., room, Text, 11.5, SOFT, &item.title);
            }
            // Access changes at once, so this is a switch and not a checkbox.
            let on = self.apps.iter().any(|a| Self::key(a) == key);
            let x = M + P - 56.;
            let (back, a) = if on { (INK, 1.) } else { (PALE, 1.) };
            c.fill(x, mid - 10., 35., 20., 10., back, a);
            let knob = if on { x + 17. } else { x + 2. };
            c.fill(knob - 0.5, mid - 7.5, 17., 17., 8.5, 0x0a1224, 0.14);
            c.fill(knob, mid - 8., 16., 16., 8., WHITE, 1.);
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
            c.text(M + 22., y + ITEM / 2., P - 44., Text, 12.5, SOFT, t);
            return Ok(());
        }
        let end = y + self.room();
        for (i, top) in self.list(c, y, count) {
            let mid = top + ITEM / 2.;
            let i = count - 1 - i;
            let (n, undone) = (self.history[i].n, self.history[i].undone);
            let mut right = M + P - 20.;
            if undone {
                let t = tr("Отменено", "Undone");
                let w = c.width(Text, 12., t);
                right -= w;
                c.text(right, mid, w + 2., Text, 12., SOFT, t);
            } else if self.history[i].undo.is_object() {
                right -= 30.;
                let (from, to) = ((mid - 15.).max(y), (mid + 15.).min(end));
                let hint = tr("Отменить действие", "Undo this action");
                let look = self.zone([right, from, 30., to - from], Act::Undo(n), hint);
                c.fill(right, mid - 15., 30., 30., 15., look.solid(), 1.);
                c.mark(right + 15., mid, 15., INK, Mark::Undo);
            }
            let e = &self.history[i];
            let color = if e.error { RED } else { e.color };
            c.buddy(M + 33., mid, 28., color, if undone { 0.45 } else { 1. }, 0.)?;
            let name = c.width(Bold, 12.5, &e.agent).min(110.);
            c.text(M + 57., mid - 8., name + 1., Bold, 12.5, color, &e.agent);
            c.text(M + 63. + name, mid - 8., 40., Text, 11.5, SOFT, &e.time);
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
            let room = right - M - 65.;
            c.text(M + 57., mid + 8.5, room, Text, 12., INK, &text);
        }
        c.unclip();
        Ok(())
    }
    /// The separate desktop introduces itself in one line. The rest is one click away.
    unsafe fn desk(&mut self, c: &Canvas, y: f32) {
        let r = [M + 8., y, P - 16., DESK - 4.];
        let look = self.zone(r, Act::Setup, "");
        if let Some(bg) = look.quiet() {
            c.fill(r[0], r[1], r[2], r[3], 15., bg, 1.);
        }
        let mid = y + (DESK - 4.) / 2.;
        let tile = if look == Look::Rest { WASH } else { WHITE };
        c.fill(M + 18., mid - 17., 34., 34., 11., tile, 1.);
        c.mark(M + 35., mid, 18., INK, Mark::Screen);
        let room = P - 67. - 34.;
        let title = tr("Отдельный рабочий стол", "Separate desktop");
        c.text(M + 67., mid - 9., room, Bold, 13.5, INK, title);
        let about = if self.sign_in_again {
            tr("Остался один шаг", "One step left")
        } else {
            tr("Для игр и упрямых программ", "For games and stubborn apps")
        };
        c.text(M + 67., mid + 9.5, room, Text, 12., SOFT, about);
        c.mark(M + P - 27., mid, 16., SOFT, Mark::Right);
    }
    unsafe fn setup(&mut self, c: &Canvas, y: f32) {
        let title = tr("Отдельный рабочий стол", "Separate desktop");
        c.text(M + 22., y + 14., P - 44., Bold, 15., INK, title);
        let (tag, x) = (tr("бета", "beta"), M + 31. + c.width(Bold, 15., title));
        let w = c.width(Text, 11., tag) + 12.;
        c.fill(x, y + 5.5, w, 18., 6., WASH, 1.);
        c.text(x + 6., y + 14.5, w, Text, 11., SOFT, tag);
        if self.sign_in_again {
            let step = tr(
                "Включено. Остался один шаг: выйдите из Windows и войдите снова. Потом откройте \
                 этот раздел ещё раз.",
                "It is on. One step left: sign out of Windows and sign in again. Then come back \
                 here.",
            );
            let tall = c.note(M + 22., y + 32., P - 44., 12.5, INK, step);
            let why = tr(
                "Без этого Windows попросит пароль и может его не принять.",
                "Without this, Windows asks for a password and may reject it.",
            );
            c.note(M + 22., y + 40. + tall, P - 44., 12., SOFT, why);
            return;
        }
        let what = tr(
            "Второй экран Windows только для агента, со своей мышью и клавиатурой. Для игр \
             и программ, которые не понимают клики в фоне. Вашу мышь он не трогает.",
            "A second Windows screen just for the agent, with its own mouse and keyboard. It is \
             for games and apps that ignore background clicks. Your screen and mouse stay yours.",
        );
        let tall = c.note(M + 22., y + 32., P - 44., 12.5, INK, what);
        let need = tr(
            "Нужна Windows Pro. Если появится запрос пароля, введите пароль учётной записи. \
             PIN не подойдёт.",
            "Needs Windows Pro. If Windows asks for a password, enter the one of your account. \
             The PIN will not work.",
        );
        c.note(M + 22., y + 40. + tall, P - 44., 12., SOFT, need);
        let on = self.session != Session::Off;
        let (act, t) = if on {
            (Act::Remove(SESSION_KEY), tr("Закрыть", "Close"))
        } else {
            (Act::Enable, tr("Включить", "Turn on"))
        };
        let w = c.width(Bold, 13., t) + 40.;
        let r = [M + 20., y + 170., w, 38.];
        let look = self.zone(r, act, "");
        c.fill(r[0], r[1], r[2], r[3], 19., look.main(), 1.);
        c.text(M + 40., y + 189., w, Bold, 13., WHITE, t);
    }
}
