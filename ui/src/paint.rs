use state::Theme;
use std::collections::HashMap;
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
        },
    },
    core::{Result, w},
};
use windows_numerics::Vector2;
pub type Rect = [f32; 4];
pub type Point = (f32, f32);
pub fn inside([x, y, w, h]: Rect, p: Point) -> bool {
    p.0 >= x && p.1 >= y && p.0 < x + w && p.1 < y + h
}
fn rect([x, y, w, h]: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
fn color(c: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c >> 16) as f32 / 255.,
        g: ((c >> 8) & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a: 1.,
    }
}
#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: u32,
    pub panel: u32,
    pub hover: u32,
    pub edge: u32,
    pub fg: u32,
    pub sub: u32,
    pub eco: u32,
    pub warn: u32,
    pub red: u32,
    pub soft: u32,
}
impl Colors {
    pub fn new(t: Theme) -> Self {
        let [bg, panel, hover, edge, fg, sub, eco, warn, red, soft] = if t == Theme::Dark {
            [
                0x111214, 0x191b1e, 0x2b2e33, 0x303337, 0xd5d8dc, 0xa7adb6, 0x70d5a3, 0xffb66b,
                0xff8386, 0x202327,
            ]
        } else {
            [
                0xf5f6f8, 0xffffff, 0xe5e9ed, 0xdce0e5, 0x1c2026, 0x505866, 0x117448, 0x995400,
                0xc02f3c, 0xf1f3f5,
            ]
        };
        Self {
            bg,
            panel,
            hover,
            edge,
            fg,
            sub,
            eco,
            warn,
            red,
            soft,
        }
    }
}
pub struct Paint {
    pub rt: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    dw: IDWriteFactory,
    fonts: HashMap<i32, IDWriteTextFormat>,
    pub c: Colors,
    pub w: f32,
    pub h: f32,
    pub dpi: u32,
    pub pixels: (u32, u32),
}
impl Paint {
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi: u32, theme: Theme) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width, height },
                ..Default::default()
            };
            let make = |kind| {
                factory.CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES {
                        r#type: kind,
                        dpiX: dpi as f32,
                        dpiY: dpi as f32,
                        ..Default::default()
                    },
                    &props,
                )
            };
            let rt = make(D2D1_RENDER_TARGET_TYPE_HARDWARE)
                .or_else(|_| make(D2D1_RENDER_TARGET_TYPE_SOFTWARE))?;
            let brush = rt.CreateSolidColorBrush(&color(0), None)?;
            Ok(Self {
                rt,
                brush,
                dw,
                fonts: HashMap::new(),
                c: Colors::new(theme),
                w: width as f32 * 96. / dpi as f32,
                h: height as f32 * 96. / dpi as f32,
                dpi,
                pixels: (width, height),
            })
        }
    }
    pub fn begin(&mut self, t: Theme) {
        self.c = Colors::new(t);
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(self.c.bg)))
        }
    }
    pub fn end(&self) -> bool {
        unsafe { self.rt.EndDraw(None, None).is_ok() }
    }
    pub fn line(&self, (x, y): Point, (a, b): Point, c: u32, th: f32) {
        unsafe {
            self.brush.SetColor(&color(c));
            self.rt.DrawLine(
                Vector2 { X: x, Y: y },
                Vector2 { X: a, Y: b },
                &self.brush,
                th,
                None,
            );
        }
    }
    pub fn path(&self, x: f32, y: f32, pts: &[(i8, i8)], c: u32) {
        for pair in pts.windows(2) {
            let p = |i: usize| (x + pair[i].0 as f32, y + pair[i].1 as f32);
            self.line(p(0), p(1), c, 1.55)
        }
    }
    pub fn fill(&self, r: Rect, rad: f32, c: u32, edge: bool) {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect: rect(r),
                radiusX: rad,
                radiusY: rad,
            };
            self.brush.SetColor(&color(c));
            self.rt.FillRoundedRectangle(&rr, &self.brush);
            if edge {
                self.brush.SetColor(&color(self.c.edge));
                self.rt.DrawRoundedRectangle(&rr, &self.brush, 1., None);
            }
        }
    }
    pub fn process_title(&mut self, name: &str, pid: u32, [x, y, w, h]: Rect) {
        self.label(name, [x, y, w - 114., h], -14, self.c.fg);
        self.num(
            &format!("PID {pid}"),
            [x + w - 110., y, 110., h],
            12,
            self.c.sub,
        );
    }
    pub fn label(&mut self, s: &str, r: Rect, size: i32, c: u32) {
        self.text(s, r, size, c, 0)
    }
    pub fn center(&mut self, s: &str, r: Rect, size: i32, c: u32) {
        self.text(s, r, size, c, 1)
    }
    pub fn num(&mut self, s: &str, r: Rect, size: i32, c: u32) {
        self.text(s, r, size, c, 2)
    }
    fn text(&mut self, s: &str, r: Rect, size: i32, c: u32, align: i32) {
        unsafe {
            if r[2] <= 0. || r[3] <= 0. || s.is_empty() {
                return;
            }
            let id = size * 10 + align;
            if let std::collections::hash_map::Entry::Vacant(e) = self.fonts.entry(id) {
                let name = if align == 2 {
                    w!("Consolas")
                } else {
                    w!("Segoe UI")
                };
                let weight = if !(0..15).contains(&size) {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                };
                let Ok(f) = self.dw.CreateTextFormat(
                    name,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size.abs() as f32,
                    w!("en-us"),
                ) else {
                    return;
                };
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetTextAlignment(
                    [
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                    ][align as usize],
                );
                let mut trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&f) {
                    let _ = f.SetTrimming(&raw mut trim, &sign);
                }
                e.insert(f);
            }
            self.brush.SetColor(&color(c));
            self.rt.DrawText(
                &s.encode_utf16().collect::<Vec<_>>(),
                &self.fonts[&id],
                &rect(r),
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }
    pub fn chart(&self, r: Rect, values: &[Option<f64>], max: f64, col: u32) {
        let [x, y, w, h] = r;
        for i in 1..4 {
            let y = y + i as f32 * h / 4.;
            self.line((x, y), (x + w, y), self.c.edge, 0.6)
        }
        let mut prev = None;
        for (i, v) in values.iter().enumerate() {
            let point = v.map(|v| {
                (
                    x + (60 - values.len() + i) as f32 * w / 59.,
                    y + h - (v / max.max(1.)).clamp(0., 1.) as f32 * h,
                )
            });
            if let (Some(a), Some(b)) = (prev, point) {
                self.line(a, b, col, 1.65);
            }
            prev = point;
        }
    }
}
