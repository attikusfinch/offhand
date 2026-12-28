//! Agent pointers drawn over the application. They never receive input.
use super::{paint::*, *};
use std::cell::Cell;

pub struct Marker {
    h: HWND,
    canvas: Canvas,
    pub target: HWND,
    pub agent: String,
    pub verb: &'static str,
    pub color: u32,
    pub start: Instant,
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub error: bool,
    pub done: bool,
    /// Seconds the pointer travels.
    pub travel: f32,
    scale: f32,
    stable: Cell<Option<(i32, i32)>>,
}
impl Drop for Marker {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.h);
        }
    }
}
pub const LIFE: f32 = 3.5;
impl Marker {
    pub unsafe fn new(target: HWND, agent: &str, color: u32, at: (i32, i32)) -> Result<Self> {
        let scale = scale(target);
        Ok(Self {
            canvas: Canvas::new(290., 92., scale)?,
            h: window(OVER, WS_EX_TRANSPARENT | WS_EX_NOACTIVATE, 0, 0)?,
            target,
            agent: agent.into(),
            verb: "",
            color,
            start: Instant::now(),
            from: at,
            to: at,
            error: false,
            done: false,
            travel: 0.24,
            scale,
            stable: Cell::new(None),
        })
    }
    /// Above the target again, even when that one is always on top too.
    pub unsafe fn raise(&self) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = SetWindowPos(self.h, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
    }
    pub unsafe fn draw(&self) -> Result<()> {
        let t = self.start.elapsed().as_secs_f32();
        let k = 1. - (1. - t / self.travel.max(0.001)).clamp(0., 1.).powi(3);
        let at = |a: i32, b: i32| a + ((b - a) as f32 * k) as i32;
        let r = rect(self.target);
        let p = POINT {
            x: r.left + at(self.from.0, self.to.0),
            y: r.top + at(self.from.1, self.to.1),
        };
        let over = GetAncestor(WindowFromPoint(p), GA_ROOT);
        if IsIconic(self.target).as_bool() || !belongs(over, self.target) {
            if IsWindowVisible(self.h).as_bool() {
                let _ = ShowWindow(self.h, SW_HIDE);
            }
            return Ok(());
        }
        let position = (p.x, p.y);
        if (self.travel + 0.5..LIFE - 0.5).contains(&t) {
            if self.stable.get() == Some(position) && IsWindowVisible(self.h).as_bool() {
                return Ok(());
            }
            self.stable.set(Some(position));
        } else {
            self.stable.set(None)
        }
        let c = &self.canvas;
        c.begin();
        let col = if self.error { RED } else { self.color };
        let verb = if self.error {
            tr("Ошибка", "Error")
        } else {
            self.verb
        };
        let name = c.width(Font::Bold, 12., &self.agent).min(130.);
        let width = name + c.width(Font::Text, 12., verb).min(110.) + 24.;
        // The label sits below and to the right, unless the window ends there.
        let left = r.right - p.x < ((width + 24.) * self.scale) as i32;
        let up = (left && p.y - r.top > (54. * self.scale) as i32)
            || r.bottom - p.y < (55. * self.scale) as i32;
        let x = if left { width + 22. } else { 32. };
        let y = if up { 54. } else { 31. };
        let bx = if left { 2. } else { x + 5. };
        let by = if up { y - 36. } else { y + 14. };
        if self.done && t < self.travel + 0.6 {
            let f = ((t - self.travel) / 0.6).clamp(0., 1.);
            c.ring(x, y, 5. + f * 22., col, 1. - f);
        }
        for i in 1..4 {
            let d = i as f32;
            c.fill(
                bx - d,
                by + 2. - d,
                width + d * 2.,
                24. + d * 2.,
                12. + d,
                0x0a1224,
                0.06,
            );
        }
        c.fill(bx - 1.5, by - 1.5, width + 3., 27., 13.5, 0xffffff, 1.);
        c.fill(bx, by, width, 24., 12., col, 1.);
        c.text(
            bx + 9.,
            by + 12.,
            131.,
            Font::Bold,
            12.,
            0xffffff,
            &self.agent,
        );
        c.text(
            bx + 15. + name,
            by + 12.,
            111.,
            Font::Text,
            12.,
            0xffffff,
            verb,
        );
        // The place of the action is the very tip of the nose.
        const SIZE: f32 = 29.;
        let nose = SIZE / 24. * 9.7;
        c.buddy(x - nose, y + nose, SIZE, col, 1., 2.)?;
        c.show(
            self.h,
            POINT {
                x: p.x - (x * self.scale).round() as i32,
                y: p.y - (y * self.scale).round() as i32,
            },
            ((LIFE - t) * 510.).clamp(0., 255.) as u8,
        )
    }
}
