//! Direct2D drawing into a transparent layered window.
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::*,
            Gdi::*,
            Imaging::IWICBitmapSource,
        },
        UI::WindowsAndMessaging::*,
    },
};
use windows_numerics::{Matrix3x2, Vector2};
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn rgba(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((c >> 16) & 255) as f32 / 255.,
        g: ((c >> 8) & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a,
    }
}
fn area(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
#[derive(Clone, Copy)]
pub enum Font {
    Text,
    Bold,
}
/// Line icons with round ends, drawn on a 24 by 24 grid.
#[derive(Clone, Copy)]
pub enum Mark {
    Close,
    Minus,
    Plus,
    Check,
    Up,
    Right,
    Back,
    Undo,
    History,
    Screen,
    Pause,
    Play,
}
/// Points of an arc, in degrees clockwise from the right.
fn arc(x: f32, y: f32, r: f32, from: f32, to: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=24).map(move |i| {
        let a = (from + (to - from) * i as f32 / 24.).to_radians();
        (x + r * a.cos(), y + r * a.sin())
    })
}
impl Mark {
    fn lines(self) -> Vec<Vec<(f32, f32)>> {
        match self {
            Mark::Close => vec![vec![(6., 6.), (18., 18.)], vec![(18., 6.), (6., 18.)]],
            Mark::Minus => vec![vec![(6., 12.), (18., 12.)]],
            Mark::Plus => vec![vec![(5., 12.), (19., 12.)], vec![(12., 5.), (12., 19.)]],
            Mark::Check => vec![vec![(4.5, 12.5), (9.5, 17.5), (19.5, 7.)]],
            Mark::Up => vec![vec![(6., 15.), (12., 9.), (18., 15.)]],
            Mark::Right => vec![vec![(9., 6.), (15., 12.), (9., 18.)]],
            Mark::Back => vec![
                vec![(19., 12.), (5., 12.)],
                vec![(11., 6.), (5., 12.), (11., 18.)],
            ],
            Mark::Undo => {
                let mut turn = vec![(4., 9.)];
                turn.extend(arc(14.5, 14.5, 5.5, -90., 90.));
                turn.push((11., 20.));
                vec![vec![(9., 14.), (4., 9.), (9., 4.)], turn]
            }
            Mark::History => {
                let mut turn: Vec<_> = arc(12., 12., 9., 180., -137.).collect();
                turn.push((3., 8.));
                vec![
                    turn,
                    vec![(3., 3.), (3., 8.), (8., 8.)],
                    vec![(12., 7.), (12., 12.), (15.5, 14.)],
                ]
            }
            Mark::Screen => {
                let corners = [
                    (19., 6., -90.),
                    (19., 14., 0.),
                    (5., 14., 90.),
                    (5., 6., 180.),
                ];
                let mut frame: Vec<_> = corners
                    .iter()
                    .flat_map(|&(x, y, a)| arc(x, y, 3., a, a + 90.))
                    .collect();
                frame.push(frame[0]);
                vec![
                    frame,
                    vec![(8., 21.), (16., 21.)],
                    vec![(12., 17.), (12., 21.)],
                ]
            }
            Mark::Pause => vec![vec![(8., 6.5), (8., 17.5)], vec![(16., 6.5), (16., 17.5)]],
            Mark::Play => vec![vec![(8.5, 6.5), (17.5, 12.), (8.5, 17.5), (8.5, 6.5)]],
        }
    }
}
pub struct Canvas {
    fac: ID2D1Factory,
    dw: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    modern: bool,
    dc: HDC,
    bmp: HBITMAP,
    prev: HGDIOBJ,
    size: SIZE,
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
impl Canvas {
    pub unsafe fn new(w: f32, h: f32, s: f32) -> Result<Self> {
        let fac: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let rt = fac.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        })?;
        let brush = rt.CreateSolidColorBrush(&rgba(0, 1.), None)?;
        let round = fac.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 1.,
                ..Default::default()
            },
            None,
        )?;
        // Windows 11 fonts, with their Windows 10 predecessors as a fallback.
        let mut fonts = None;
        dw.GetSystemFontCollection(&mut fonts, false)?;
        let has = |name: PCWSTR| {
            let (mut i, mut found) = (0, BOOL(0));
            fonts
                .as_ref()
                .is_some_and(|f| f.FindFamilyName(name, &mut i, &mut found).is_ok())
                && found.as_bool()
        };
        let modern = has(w!("Segoe UI Variable Text"));
        let size = SIZE {
            cx: (w * s).ceil() as i32,
            cy: (h * s).ceil() as i32,
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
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
        let this = Self {
            fac,
            dw,
            rt,
            brush,
            round,
            modern,
            dc,
            bmp,
            prev,
            size,
        };
        this.rt.BindDC(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: size.cx,
                bottom: size.cy,
            },
        )?;
        this.rt.SetDpi(96. * s, 96. * s);
        this.rt
            .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Ok(this)
    }
    pub unsafe fn begin(&self) {
        self.rt.BeginDraw();
        self.rt.Clear(Some(&rgba(0, 0.)));
    }
    pub unsafe fn show(&self, h: HWND, p: POINT, alpha: u8) -> Result<()> {
        self.rt.EndDraw(None, None)?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            h,
            None,
            Some(&p),
            Some(&self.size),
            Some(self.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )?;
        if !IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        Ok(())
    }
    pub unsafe fn clip(&self, x: f32, y: f32, w: f32, h: f32) {
        self.rt
            .PushAxisAlignedClip(&area(x, y, w, h), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    pub unsafe fn unclip(&self) {
        self.rt.PopAxisAlignedClip();
    }
    #[allow(clippy::too_many_arguments)] // Coordinates and paint parameters
    pub unsafe fn fill(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: u32, a: f32) {
        self.brush.SetColor(&rgba(c, a));
        self.rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area(x, y, w, h),
                radiusX: r,
                radiusY: r,
            },
            &self.brush,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn stroke(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        c: u32,
        width: f32,
        a: f32,
    ) {
        self.brush.SetColor(&rgba(c, a));
        self.rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area(x, y, w, h),
                radiusX: r,
                radiusY: r,
            },
            &self.brush,
            width,
            None,
        )
    }
    pub unsafe fn ring(&self, x: f32, y: f32, r: f32, c: u32, a: f32) {
        self.brush.SetColor(&rgba(c, a));
        self.rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: pt(x, y),
                radiusX: r,
                radiusY: r,
            },
            &self.brush,
            2.,
            None,
        );
    }
    /// A pointer with its tip at x, y. Agents use the mirrored one: it is the other hand.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn pointer(
        &self,
        x: f32,
        y: f32,
        size: f32,
        mirrored: bool,
        c: u32,
        a: f32,
        rim: f32,
    ) -> Result<()> {
        let k = size / 20.;
        let side = if mirrored { -k } else { k };
        let path = self.fac.CreatePathGeometry()?;
        let sink = path.Open()?;
        let p = |px: f32, py: f32| pt(x + px * side, y + py * k);
        sink.BeginFigure(p(1., 1.), D2D1_FIGURE_BEGIN_FILLED);
        for (px, py) in [(6.6, 19.), (9.9, 11.), (18.2, 7.6)] {
            sink.AddLine(p(px, py))
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        let soft = 2.2 * k;
        if rim > 0. {
            self.brush.SetColor(&rgba(0xffffff, a));
            self.rt
                .DrawGeometry(&path, &self.brush, soft + rim * 2., &self.round);
        }
        // The stroke of the same color rounds the corners.
        self.brush.SetColor(&rgba(c, a));
        self.rt.DrawGeometry(&path, &self.brush, soft, &self.round);
        self.rt.FillGeometry(&path, &self.brush, None);
        Ok(())
    }
    /// An agent in person: a chubby pointer of the other hand, with eyes.
    /// The box is size by size, its center at x, y.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn buddy(&self, x: f32, y: f32, size: f32, c: u32, a: f32, rim: f32) -> Result<()> {
        let k = size / 24.;
        let path = self.fac.CreatePathGeometry()?;
        let sink = path.Open()?;
        let p = |px: f32, py: f32| pt(x + (10. - px) * k, y + (py - 10.) * k);
        sink.BeginFigure(p(2.6, 2.6), D2D1_FIGURE_BEGIN_FILLED);
        for (px, py) in [(7.4, 18.6), (10.6, 11.6), (18.4, 7.8)] {
            sink.AddLine(p(px, py))
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        if rim > 0. {
            self.brush.SetColor(&rgba(0xffffff, a));
            let width = 6.4 * k + rim * 2.;
            self.rt.DrawGeometry(&path, &self.brush, width, &self.round);
        }
        self.brush.SetColor(&rgba(c, a));
        self.rt
            .DrawGeometry(&path, &self.brush, 6.4 * k, &self.round);
        self.rt.FillGeometry(&path, &self.brush, None);
        for (px, py) in [(5.6, 7.6), (9.6, 6.6)] {
            let e = p(px, py);
            let (w, h) = (2. * k, 4. * k);
            self.fill(e.X - w / 2., e.Y - h / 2., w, h, w / 2., 0xffffff, a);
        }
        Ok(())
    }
    /// A picture with rounded corners, so square icons match the rest.
    pub unsafe fn image(&self, i: &IWICBitmapSource, x: f32, y: f32, size: f32, a: f32) {
        let draw = || -> Result<()> {
            let b = self.rt.CreateBitmapFromWicBitmap(i, None)?;
            let real = b.GetSize();
            let brush = self.rt.CreateBitmapBrush(&b, None, None)?;
            brush.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
            brush.SetOpacity(a);
            brush.SetTransform(&Matrix3x2 {
                M11: size / real.width,
                M12: 0.,
                M21: 0.,
                M22: size / real.height,
                M31: x,
                M32: y,
            });
            let r = size * 0.28;
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: area(x, y, size, size),
                    radiusX: r,
                    radiusY: r,
                },
                &brush,
            );
            Ok(())
        };
        let _ = draw();
    }
    unsafe fn layout(&self, font: Font, size: f32, w: f32, t: &str) -> Result<IDWriteTextLayout> {
        let (family, weight) = match (font, self.modern) {
            (Font::Text, true) => (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_NORMAL),
            (Font::Bold, true) => (w!("Segoe UI Variable Text"), DWRITE_FONT_WEIGHT_SEMI_BOLD),
            (Font::Text, false) => (w!("Segoe UI"), DWRITE_FONT_WEIGHT_NORMAL),
            (Font::Bold, false) => (w!("Segoe UI"), DWRITE_FONT_WEIGHT_SEMI_BOLD),
        };
        let f = self.dw.CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        f.SetTrimming(
            &DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            },
            &self.dw.CreateEllipsisTrimmingSign(&f)?,
        )?;
        let data: Vec<_> = t.encode_utf16().collect();
        self.dw.CreateTextLayout(&data, &f, w.max(1.), 40.)
    }
    pub unsafe fn width(&self, font: Font, size: f32, t: &str) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(font, size, 600., t) {
            Ok(l) if l.GetMetrics(&mut m).is_ok() => m.width.ceil() + 1.,
            _ => 0.,
        }
    }
    /// One line, vertically centered on y and shortened with an ellipsis to fit w.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn text(&self, x: f32, y: f32, w: f32, font: Font, size: f32, c: u32, t: &str) {
        let Ok(l) = self.layout(font, size, w, t) else {
            return;
        };
        let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        self.brush.SetColor(&rgba(c, 1.));
        self.rt
            .DrawTextLayout(pt(x, y - 20.), &l, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
    }
    /// Several lines from y down, wrapped at w.
    /// Returns their height.
    pub unsafe fn note(&self, x: f32, y: f32, w: f32, size: f32, c: u32, t: &str) -> f32 {
        let Ok(l) = self.layout(Font::Text, size, w, t) else {
            return 0.;
        };
        let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        let _ = l.SetMaxHeight(400.);
        self.brush.SetColor(&rgba(c, 1.));
        self.rt
            .DrawTextLayout(pt(x, y), &l, &self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = l.GetMetrics(&mut m);
        m.height
    }
    /// An icon in a box of the given size, its center at x, y.
    pub unsafe fn mark(&self, x: f32, y: f32, size: f32, c: u32, mark: Mark) {
        let k = size / 24.;
        let draw = || -> Result<()> {
            let path = self.fac.CreatePathGeometry()?;
            let sink = path.Open()?;
            for line in mark.lines() {
                let mut points = line
                    .iter()
                    .map(|p| pt(x + (p.0 - 12.) * k, y + (p.1 - 12.) * k));
                if let Some(p) = points.next() {
                    sink.BeginFigure(p, D2D1_FIGURE_BEGIN_FILLED);
                    points.for_each(|p| sink.AddLine(p));
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
            }
            sink.Close()?;
            self.brush.SetColor(&rgba(c, 1.));
            let width = match mark {
                Mark::Pause => 4.6 * k,
                Mark::Play => 4. * k,
                _ => 1.6,
            };
            if let Mark::Play = mark {
                self.rt.FillGeometry(&path, &self.brush, None);
            }
            self.rt.DrawGeometry(&path, &self.brush, width, &self.round);
            Ok(())
        };
        let _ = draw();
    }
}
