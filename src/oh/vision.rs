//! Pictures and text of a window that may be covered by others. Nothing is written to disk.
use offhand_core::*;
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};
use windows::{
    core::*,
    Graphics::Imaging::*,
    Media::Ocr::OcrEngine,
    Storage::Streams::*,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};
const LONG_SIDE: i32 = 1568;

pub struct Dib {
    dc: HDC,
    bmp: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
}
impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
impl Dib {
    unsafe fn new(w: i32, h: i32) -> Result<Self> {
        if !(1..=16000).contains(&w) || !(1..=16000).contains(&h) {
            return Err(Error::from(E_INVALIDARG));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let dc = CreateCompatibleDC(None);
        let prev = SelectObject(dc, bmp.into());
        Ok(Self {
            dc,
            bmp,
            prev,
            bits: bits as _,
            w,
            h,
        })
    }
    /// BGRA bytes with alpha forced to opaque, because GDI leaves it undefined.
    unsafe fn pixels(&mut self) -> &mut [u8] {
        let _ = GdiFlush();
        let px = std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize);
        px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        px
    }
    unsafe fn resized(&self, w: i32, h: i32) -> Result<Self> {
        let out = Self::new(w, h)?;
        SetStretchBltMode(out.dc, HALFTONE);
        StretchBlt(
            out.dc,
            0,
            0,
            w,
            h,
            Some(self.dc),
            0,
            0,
            self.w,
            self.h,
            SRCCOPY,
        )
        .ok()?;
        Ok(out)
    }
    unsafe fn blank(&mut self) -> bool {
        let px = &*self.pixels();
        px.chunks_exact(4).all(|p| p == &px[..4])
    }
}
/// Coordinate system of one picture. Actions by coordinates must bring it back unchanged.
pub struct View {
    /// Area on the screen, in physical pixels.
    pub area: RECT,
    /// Screen pixels per picture pixel.
    pub k: f64,
    pub token: String,
}
/// The part the user sees. The window itself also has invisible borders for resizing.
fn seen(h: HWND) -> RECT {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    let p = &mut r as *mut _ as _;
    let ok = unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, p, size) };
    if ok.is_ok() && r.right > r.left && r.bottom > r.top {
        r
    } else {
        rect(h)
    }
}
pub fn family(h: HWND) -> Vec<HWND> {
    unsafe extern "system" fn add(w: HWND, l: LPARAM) -> BOOL {
        let (target, list) = &mut *(l.0 as *mut (HWND, Vec<HWND>));
        if w != *target
            && IsWindowVisible(w).as_bool()
            && !IsIconic(w).as_bool()
            && class(w) != "tooltips_class32"
            && belongs(w, *target)
        {
            let r = rect(w);
            if r.right - r.left > 1 && r.bottom - r.top > 1 {
                list.push(w)
            }
        }
        true.into()
    }
    // Top of the z order first, the main window last.
    let mut data = (h, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut data as *mut _ as _));
    }
    data.1.push(h);
    data.1
}
fn view_of(area: RECT, seed: impl Hash) -> View {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut hash = DefaultHasher::new();
    (w, h, seed).hash(&mut hash);
    View {
        area,
        k: (w.max(h) as f64 / LONG_SIDE as f64).max(1.),
        token: format!("v{:08x}", hash.finish() as u32),
    }
}
pub fn view(h: HWND, real: bool) -> View {
    if real {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let area = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        return view_of(area, "session");
    }
    let list = family(h);
    let r = seen(h);
    let mut area = r;
    for &w in &list {
        let p = seen(w);
        area.left = area.left.min(p.left);
        area.top = area.top.min(p.top);
        area.right = area.right.max(p.right);
        area.bottom = area.bottom.max(p.bottom);
    }
    // Moving the whole window keeps the picture valid. Resizing it or opening a menu does not.
    let ids = list.iter().map(|w| w.0 as usize).collect::<Vec<_>>();
    view_of(area, (ids, area.left - r.left, area.top - r.top))
}
unsafe fn capture(h: HWND, real: bool, v: &View) -> Result<Dib> {
    let out = Dib::new(v.area.right - v.area.left, v.area.bottom - v.area.top)?;
    if real {
        let screen = GetDC(None);
        let done = BitBlt(
            out.dc,
            0,
            0,
            out.w,
            out.h,
            Some(screen),
            0,
            0,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(None, screen);
        done?;
        return Ok(out);
    }
    for w in family(h).into_iter().rev() {
        if IsHungAppWindow(w).as_bool() {
            return Err(Error::new(E_FAIL, "окно не отвечает"));
        }
        let p = rect(w);
        // An application that ignores scaling draws in its own, smaller coordinates.
        let mine = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(w));
        let own = rect(w);
        let part = Dib::new(own.right - own.left, own.bottom - own.top);
        let drawn = part
            .as_ref()
            .is_ok_and(|d| PrintWindow(w, d.dc, PRINT_WINDOW_FLAGS(2)).as_bool());
        SetThreadDpiAwarenessContext(mine);
        let part = part?;
        if !drawn {
            return Err(Error::new(E_FAIL, "окно не отдаёт изображение"));
        }
        let shown = seen(w);
        let saved = SaveDC(out.dc);
        IntersectClipRect(
            out.dc,
            shown.left - v.area.left,
            shown.top - v.area.top,
            shown.right - v.area.left,
            shown.bottom - v.area.top,
        );
        SetStretchBltMode(out.dc, HALFTONE);
        let copied = StretchBlt(
            out.dc,
            p.left - v.area.left,
            p.top - v.area.top,
            p.right - p.left,
            p.bottom - p.top,
            Some(part.dc),
            0,
            0,
            part.w,
            part.h,
            SRCCOPY,
        );
        let _ = RestoreDC(out.dc, saved);
        copied.ok()?;
    }
    Ok(out)
}
unsafe fn encode(d: &mut Dib, id: GUID) -> Result<Vec<u8>> {
    let stream = InMemoryRandomAccessStream::new()?;
    let enc = BitmapEncoder::CreateAsync(id, &stream)?.join()?;
    enc.SetPixelData(
        BitmapPixelFormat::Bgra8,
        BitmapAlphaMode::Ignore,
        d.w as u32,
        d.h as u32,
        96.,
        96.,
        d.pixels(),
    )?;
    enc.FlushAsync()?.join()?;
    let len = stream.Size()? as u32;
    let read = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    read.LoadAsync(len)?.join()?;
    let mut out = vec![0; len as usize];
    read.ReadBytes(&mut out)?;
    Ok(out)
}
fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() {
                ABC[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            })
        }
    }
    out
}
pub fn unbase64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}
/// Turns any text on any background into dark on white. The recognizer picks one polarity for the
/// whole picture, so a dark title bar would otherwise hide the text of a light page.
fn flatten(px: &mut [u8], w: usize, h: usize, r: usize) {
    let gray = |p: &[u8]| (p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8;
    let mut sums = vec![0u32; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut line = 0;
        for x in 0..w {
            line += gray(&px[(y * w + x) * 4..]);
            sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1].wrapping_add(line);
        }
    }
    for y in 0..h {
        let (t, b) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (l, e) = (x.saturating_sub(r), (x + r + 1).min(w));
            let at = |y: usize, x: usize| sums[y * (w + 1) + x];
            let sum = at(b, e)
                .wrapping_sub(at(t, e))
                .wrapping_sub(at(b, l))
                .wrapping_add(at(t, l));
            let mean = sum / ((b - t) * (e - l)) as u32;
            let p = &mut px[(y * w + x) * 4..][..3];
            let d = gray(p).abs_diff(mean).saturating_sub(14) * 2;
            p.fill(255 - d.min(255) as u8);
        }
    }
}
struct Word {
    text: String,
    /// left, top, right, bottom
    b: [f64; 4],
}
fn join(words: &[Word]) -> (String, [f64; 4]) {
    let text = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let b = words.iter().fold([f64::MAX, f64::MAX, 0., 0.], |a, w| {
        [
            a[0].min(w.b[0]),
            a[1].min(w.b[1]),
            a[2].max(w.b[2]),
            a[3].max(w.b[3]),
        ]
    });
    (text, b)
}
/// Recognized pieces of text, in pixels of the original picture.
/// Borders of fields and buttons confuse the recognizer. A border is a shape with other shapes
/// inside, and a letter never is.
fn unframe(px: &mut [u8], w: usize, h: usize) {
    let mut seen = vec![false; w * h];
    let mut shapes: Vec<([usize; 4], Vec<usize>)> = Vec::new();
    let ink = |px: &[u8], i: usize| px[i * 4] < 200;
    for start in 0..w * h {
        if seen[start] || !ink(px, start) {
            continue;
        }
        seen[start] = true;
        let (mut b, mut list, mut next) = ([w, h, 0, 0], vec![start], 0);
        while next < list.len() {
            let i = list[next];
            next += 1;
            let (x, y) = (i % w, i / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            for ny in y.saturating_sub(1)..(y + 2).min(h) {
                for nx in x.saturating_sub(1)..(x + 2).min(w) {
                    let n = ny * w + nx;
                    if !seen[n] && ink(px, n) {
                        seen[n] = true;
                        list.push(n)
                    }
                }
            }
        }
        shapes.push((b, list));
    }
    for (b, list) in &shapes {
        if b[2] - b[0] < 12 || b[3] - b[1] < 12 {
            continue;
        }
        let frame = shapes
            .iter()
            .any(|(o, l)| o[0] > b[0] && o[1] > b[1] && o[2] < b[2] && o[3] < b[3] && l.len() > 3);
        if frame {
            for &i in list {
                let (x, y) = (i % w, i / w);
                for ny in y.saturating_sub(1)..(y + 2).min(h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(w) {
                        px[(ny * w + nx) * 4..][..3].fill(255)
                    }
                }
            }
        }
    }
}
unsafe fn read(engine: &OcrEngine, d: &Dib, up: f64) -> Result<Vec<Vec<Word>>> {
    let size = |n: i32| (n as f64 * up).round() as i32;
    let mut big = d.resized(size(d.w), size(d.h))?;
    let writer = DataWriter::new()?;
    writer.WriteBytes(big.pixels())?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        big.w,
        big.h,
    )?;
    let mut parts: Vec<Vec<Word>> = Vec::new();
    for line in engine.RecognizeAsync(&bmp)?.join()?.Lines()? {
        // One recognized line can span several columns. Split it at wide gaps.
        let mut right = f64::MIN;
        for w in line.Words()? {
            let r = w.BoundingRect()?;
            let b = [r.X, r.Y, r.X + r.Width, r.Y + r.Height].map(|n| n as f64 / up);
            if b[0] - right > (b[3] - b[1]) * 1.8 {
                parts.push(Vec::new())
            }
            right = b[2];
            if let Some(p) = parts.last_mut() {
                let text = w.Text()?.to_string();
                p.push(Word { text, b })
            }
        }
        // The next line always starts a new piece.
        parts.push(Vec::new());
    }
    parts.retain(|p| !p.is_empty());
    Ok(parts)
}
unsafe fn recognize(d: &Dib, filter: &str, to_view: f64) -> Result<Vec<Value>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    // Interface text is small, so it is enlarged. No single preparation finds every line,
    // so each next pass fills the gaps of the previous ones.
    let long = d.w.max(d.h) as f64;
    let limit = (OcrEngine::MaxImageDimension()? as f64).min(6000.);
    let fit = |up: f64| up.min((limit / long).max(1.));
    let mut parts: Vec<Vec<Word>> = Vec::new();
    let mut clean = d.resized(d.w, d.h)?;
    flatten(clean.pixels(), d.w as usize, d.h as usize, 12);
    unframe(clean.pixels(), d.w as usize, d.h as usize);
    for (d, up) in [(d, 2.), (&clean, 2.), (&clean, 3.)] {
        for extra in read(&engine, d, fit(up))? {
            let free = |w: &Word| {
                !parts.iter().any(|p| {
                    let b = join(p).1;
                    w.b[0] < b[2] && b[0] < w.b[2] && w.b[1] < b[3] && b[1] < w.b[3]
                })
            };
            // Passes cut lines differently, so only the words not seen yet are taken.
            let mut fresh = vec![Vec::new()];
            for w in extra {
                if !free(&w) {
                    fresh.push(Vec::new())
                } else if let Some(run) = fresh.last_mut() {
                    run.push(w)
                }
            }
            parts.extend(fresh.into_iter().filter(|run| !run.is_empty()));
        }
    }
    // The recognizer often takes a capital O for zero.
    let plain = |t: &str| t.to_lowercase().replace('0', "o");
    let filter = plain(filter);
    let mut out = Vec::new();
    for p in &parts {
        let mut found = join(p);
        if !filter.is_empty() {
            // Narrow the box to the shortest run of words with the text, to click exactly on it.
            let hit = (1..=p.len())
                .flat_map(|n| p.windows(n))
                .map(join)
                .find(|(t, _)| plain(t).contains(&filter));
            match hit {
                Some(h) => found = h,
                None => continue,
            }
        }
        let (text, b) = found;
        let n = |v: f64| (v / to_view).round() as i32;
        out.push(json!({"text":text,"x":n((b[0]+b[2])/2.),"y":n((b[1]+b[3])/2.),"w":n(b[2]-b[0]),"h":n(b[3]-b[1])}));
    }
    out.sort_by_key(|v| (v["y"].as_i64().unwrap_or(0) / 8, v["x"].as_i64()));
    out.truncate(400);
    Ok(out)
}
pub fn snapshot(
    h: HWND,
    real: bool,
    image: bool,
    text: bool,
    filter: &str,
) -> windows::core::Result<Value> {
    unsafe {
        let v = view(h, real);
        let mut d = capture(h, real, &v)?;
        let n = |x: i32| ((x as f64 / v.k).round() as i32).max(1);
        let (w, height) = (n(d.w), n(d.h));
        let mut out = json!({"view":v.token,"width":w,"height":height});
        if d.blank() {
            out["blank"] = json!(true);
        }
        if text {
            out["text"] = json!(recognize(&d, filter, v.k)?);
        }
        if image {
            if v.k > 1. {
                d = d.resized(w, height)?
            }
            let mut mime = "image/png";
            let mut data = encode(&mut d, BitmapEncoder::PngEncoderId()?)?;
            if data.len() > 900_000 {
                mime = "image/jpeg";
                data = encode(&mut d, BitmapEncoder::JpegEncoderId()?)?;
            }
            out["mime"] = json!(mime);
            out["image"] = json!(base64(&data));
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::unframe;
    #[test]
    fn removes_borders_and_keeps_letters() {
        const N: usize = 40;
        let mut px = vec![255u8; N * N * 4];
        let ring = |px: &mut [u8], a: usize, b: usize| {
            for i in a..=b {
                for (x, y) in [(i, a), (i, b), (a, i), (b, i)] {
                    px[(y * N + x) * 4..][..3].fill(0)
                }
            }
        };
        // A border with the letter O in it.
        ring(&mut px, 4, 34);
        ring(&mut px, 14, 22);
        unframe(&mut px, N, N);
        let at = |x: usize, y: usize| px[(y * N + x) * 4];
        assert_eq!((at(4, 4), at(34, 20)), (255, 255));
        assert_eq!((at(14, 14), at(22, 18)), (0, 0));
    }
}
