//! Drawing in the approved look: colours, letters, the logo and the shapes of
//! the controls. Everything is measured in 96-DPI units and scaled by Direct2D.

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory, ID2D1PathGeometry,
    ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_LINE_SPACING_METHOD_UNIFORM,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, SRCCOPY,
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn inset(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.w - 2.0 * by,
            self.h - 2.0 * by,
        )
    }
    fn rect(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
    fn rounded(self, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.rect(),
            radiusX: radius,
            radiusY: radius,
        }
    }
}

const fn rgb(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: alpha,
    }
}

pub struct Theme {
    pub dark: bool,
    pub background: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub muted: D2D1_COLOR_F,
    pub fill: D2D1_COLOR_F,
    pub line: D2D1_COLOR_F,
    pub button: D2D1_COLOR_F,
    pub on_button: D2D1_COLOR_F,
    pub card: D2D1_COLOR_F,
}

pub const LIGHT: Theme = Theme {
    dark: false,
    background: rgb(0xf4f4f5, 1.0),
    text: rgb(0x18181b, 1.0),
    muted: rgb(0x66666d, 1.0),
    fill: rgb(0x18181b, 0.06),
    line: rgb(0x18181b, 0.12),
    button: rgb(0x18181b, 1.0),
    on_button: rgb(0xffffff, 1.0),
    card: rgb(0xffffff, 1.0),
};

pub const DARK: Theme = Theme {
    dark: true,
    background: rgb(0x111113, 1.0),
    text: rgb(0xf4f4f5, 1.0),
    muted: rgb(0xa1a1aa, 1.0),
    fill: rgb(0xffffff, 0.08),
    line: rgb(0xffffff, 0.13),
    button: rgb(0xf4f4f5, 1.0),
    on_button: rgb(0x18181b, 1.0),
    card: rgb(0x1b1b1e, 1.0),
};

/// The sizes of letters the window uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letters {
    Title,
    Body,
    Button,
    Link,
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Painter {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    family: PCWSTR,
}

impl Painter {
    pub fn new() -> Result<Self> {
        // SAFETY: plain factory creation; the pointers passed are live locals.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            let has = |name: PCWSTR| {
                let (mut index, mut exists) = (0, false.into());
                fonts.as_ref().is_some_and(|fonts| {
                    fonts.FindFamilyName(name, &mut index, &mut exists).is_ok() && exists.as_bool()
                })
            };
            let family = if has(w!("Segoe UI Variable Text")) {
                w!("Segoe UI Variable Text")
            } else {
                w!("Segoe UI")
            };
            Ok(Self {
                target: Self::target(&factory)?,
                factory,
                write,
                family,
            })
        }
    }

    unsafe fn target(factory: &ID2D1Factory) -> Result<ID2D1DCRenderTarget> {
        factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        })
    }

    fn format(&self, letters: Letters, align: Align) -> Result<IDWriteTextFormat> {
        let (size, weight, line) = match letters {
            Letters::Title => (24.0, DWRITE_FONT_WEIGHT_MEDIUM, None),
            Letters::Body => (14.0, DWRITE_FONT_WEIGHT_NORMAL, Some(21.0)),
            Letters::Button => (14.0, DWRITE_FONT_WEIGHT_MEDIUM, None),
            Letters::Link => (13.0, DWRITE_FONT_WEIGHT_NORMAL, None),
            Letters::Small => (12.0, DWRITE_FONT_WEIGHT_NORMAL, Some(16.0)),
        };
        // SAFETY: the family name is a static string.
        unsafe {
            let format = self.write.CreateTextFormat(
                self.family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            format.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            if let Some(line) = line {
                format.SetLineSpacing(
                    DWRITE_LINE_SPACING_METHOD_UNIFORM,
                    line,
                    line * 0.5 + size * 0.36,
                )?;
            }
            let ellipsis = self.write.CreateEllipsisTrimmingSign(&format)?;
            format.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                },
                &ellipsis,
            )?;
            Ok(format)
        }
    }

    fn layout(
        &self,
        text: &str,
        letters: Letters,
        align: Align,
        w: f32,
        h: f32,
    ) -> Result<IDWriteTextLayout> {
        let text = text.encode_utf16().collect::<Vec<_>>();
        // SAFETY: the slice carries its own length.
        unsafe {
            self.write
                .CreateTextLayout(&text, &self.format(letters, align)?, w, h)
        }
    }

    /// The width of a single line of text.
    pub fn width(&self, text: &str, letters: Letters) -> f32 {
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: the metrics are a live local.
        let measured = self
            .layout(text, letters, Align::Left, 4096.0, 100.0)
            .and_then(|layout| unsafe { layout.GetMetrics(&mut metrics) });
        match measured {
            Ok(()) => metrics.widthIncludingTrailingWhitespace.ceil(),
            Err(_) => text.chars().count() as f32 * 8.0,
        }
    }

    /// Draws one control or the whole window into `hdc`. The picture is made
    /// aside, with its own transparency, and copied at once.
    pub fn draw(
        &mut self,
        hdc: HDC,
        pixels: (i32, i32),
        dpi: u32,
        picture: impl Fn(&Canvas) -> Result<()>,
    ) -> Result<()> {
        if pixels.0 <= 0 || pixels.1 <= 0 {
            return Ok(());
        }
        let canvas = Picture::new(pixels)?;
        // SAFETY: the target is bound to a live memory context only for the
        // time between BeginDraw and EndDraw.
        unsafe {
            let bounds = RECT {
                left: 0,
                top: 0,
                right: pixels.0,
                bottom: pixels.1,
            };
            self.target.BindDC(canvas.dc, &bounds)?;
            self.target.SetDpi(dpi as f32, dpi as f32);
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = picture(&Canvas { painter: self });
            let ended = self.target.EndDraw(None, None);
            if ended
                .as_ref()
                .is_err_and(|error| error.code() == D2DERR_RECREATE_TARGET)
            {
                self.target = Self::target(&self.factory)?;
            }
            drawn.and(ended)?;
            BitBlt(
                hdc,
                0,
                0,
                pixels.0,
                pixels.1,
                Some(canvas.dc),
                0,
                0,
                SRCCOPY,
            )
        }
    }
}

/// A 32-bit picture in memory.
pub struct Picture {
    pub dc: HDC,
    bitmap: HBITMAP,
    #[cfg(debug_assertions)]
    bits: *const u8,
    #[cfg(debug_assertions)]
    bytes: usize,
}

impl Picture {
    pub fn new((width, height): (i32, i32)) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Top row first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: both objects are created here and freed once by `drop`.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                #[cfg(debug_assertions)]
                bits: bits.cast(),
                #[cfg(debug_assertions)]
                bytes: width as usize * height as usize * 4,
            })
        }
    }

    #[cfg(debug_assertions)]
    pub fn pixels(&self) -> &[u8] {
        // SAFETY: the section holds exactly this many bytes while it lives.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::GdiFlush();
            std::slice::from_raw_parts(self.bits, self.bytes)
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: the context goes first, which frees the bitmap from it.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// Steps of an outline, in the coordinates of the logo's own file.
enum Step {
    Line(f32, f32),
    Curve([f32; 6]),
    Bend([f32; 4]),
}

const LETTER: ((f32, f32), &[Step]) = (
    (0.0, 0.0),
    &[
        Step::Line(84.0, 0.0),
        Step::Curve([107.0, 0.0, 124.0, 16.0, 124.0, 37.0]),
        Step::Curve([124.0, 56.0, 110.0, 72.0, 88.0, 74.0]),
        Step::Line(122.0, 108.0),
        Step::Line(89.0, 108.0),
        Step::Line(37.0, 55.0),
        Step::Line(37.0, 108.0),
        Step::Line(1.0, 108.0),
        Step::Line(15.0, 63.0),
        Step::Bend([18.0, 50.0, 32.0, 50.0]),
        Step::Line(86.0, 50.0),
        Step::Curve([103.0, 50.0, 104.0, 24.0, 86.0, 24.0]),
        Step::Line(22.0, 24.0),
    ],
);

const FOLD: ((f32, f32), &[Step]) = (
    (37.0, 55.0),
    &[
        Step::Line(37.0, 108.0),
        Step::Line(1.0, 108.0),
        Step::Line(15.0, 63.0),
        Step::Bend([18.0, 50.0, 32.0, 50.0]),
    ],
);

const CHECK: ((f32, f32), &[Step]) = ((3.0, 6.8), &[Step::Line(5.5, 9.3), Step::Line(10.2, 4.2)]);

const FOLDER: ((f32, f32), &[Step]) = (
    (1.0, 3.0),
    &[
        Step::Line(6.0, 3.0),
        Step::Line(7.6, 5.0),
        Step::Line(15.0, 5.0),
        Step::Line(15.0, 13.5),
        Step::Line(1.0, 13.5),
    ],
);

fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub struct Canvas<'a> {
    painter: &'a Painter,
}

impl Canvas<'_> {
    fn brush(&self, color: D2D1_COLOR_F) -> Result<ID2D1SolidColorBrush> {
        // SAFETY: the colour is a live local.
        unsafe { self.painter.target.CreateSolidColorBrush(&color, None) }
    }

    pub fn clear(&self, color: D2D1_COLOR_F) {
        // SAFETY: called between BeginDraw and EndDraw, like everything here.
        unsafe { self.painter.target.Clear(Some(&color)) }
    }

    pub fn fill(&self, area: Area, radius: f32, color: D2D1_COLOR_F) -> Result<()> {
        // SAFETY: see `clear`.
        unsafe {
            self.painter
                .target
                .FillRoundedRectangle(&area.rounded(radius), &self.brush(color)?);
        }
        Ok(())
    }

    /// An outline drawn inside `area`.
    pub fn outline(&self, area: Area, radius: f32, width: f32, color: D2D1_COLOR_F) -> Result<()> {
        let half = width / 2.0;
        // SAFETY: see `clear`.
        unsafe {
            self.painter.target.DrawRoundedRectangle(
                &area.inset(half).rounded(radius - half),
                &self.brush(color)?,
                width,
                None,
            );
        }
        Ok(())
    }

    pub fn text(
        &self,
        text: &str,
        letters: Letters,
        align: Align,
        area: Area,
        color: D2D1_COLOR_F,
    ) -> Result<()> {
        let layout = self.painter.layout(text, letters, align, area.w, area.h)?;
        // SAFETY: see `clear`.
        unsafe {
            self.painter.target.DrawTextLayout(
                at(area.x, area.y),
                &layout,
                &self.brush(color)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }

    pub fn cross(&self, x: f32, y: f32, size: f32, color: D2D1_COLOR_F) -> Result<()> {
        let half = size / 2.0;
        let brush = self.brush(color)?;
        for side in [-1.0, 1.0] {
            // SAFETY: see `clear`.
            unsafe {
                self.painter.target.DrawLine(
                    at(x - half, y - half * side),
                    at(x + half, y + half * side),
                    &brush,
                    1.2,
                    None,
                );
            }
        }
        Ok(())
    }

    pub fn check(&self, x: f32, y: f32, color: D2D1_COLOR_F) -> Result<()> {
        self.stroke(&CHECK, false, x, y, 1.5, color)
    }

    pub fn folder(&self, x: f32, y: f32, color: D2D1_COLOR_F) -> Result<()> {
        self.stroke(&FOLDER, true, x, y, 1.2, color)
    }

    fn stroke(
        &self,
        steps: &((f32, f32), &[Step]),
        closed: bool,
        x: f32,
        y: f32,
        width: f32,
        color: D2D1_COLOR_F,
    ) -> Result<()> {
        let shape = self.shape(steps, closed)?;
        // SAFETY: see `clear`; the transform is put back at once.
        unsafe {
            let target = &self.painter.target;
            target.SetTransform(&Matrix3x2::translation(x, y));
            target.DrawGeometry(&shape, &self.brush(color)?, width, None);
            target.SetTransform(&Matrix3x2::identity());
        }
        Ok(())
    }

    fn shape(&self, steps: &((f32, f32), &[Step]), closed: bool) -> Result<ID2D1PathGeometry> {
        // SAFETY: the sink is opened and closed once; segments are live locals.
        unsafe {
            let shape = self.painter.factory.CreatePathGeometry()?;
            let sink = shape.Open()?;
            let (begin, end) = if closed {
                (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
            } else {
                (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
            };
            sink.BeginFigure(at(steps.0 .0, steps.0 .1), begin);
            for step in steps.1 {
                match *step {
                    Step::Line(x, y) => sink.AddLine(at(x, y)),
                    Step::Curve([a, b, c, d, e, f]) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: at(a, b),
                        point2: at(c, d),
                        point3: at(e, f),
                    }),
                    Step::Bend([a, b, c, d]) => {
                        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: at(a, b),
                            point2: at(c, d),
                        });
                    }
                }
            }
            sink.EndFigure(end);
            sink.Close()?;
            Ok(shape)
        }
    }

    /// A gradient whose direction is given in parts of `bounds`.
    fn gradient(&self, bounds: Area, end: (f32, f32), from: u32, to: u32) -> Result<ID2D1Brush> {
        let stops = [(0.0, from), (1.0, to)].map(|(position, color)| D2D1_GRADIENT_STOP {
            position,
            color: rgb(color, 1.0),
        });
        // SAFETY: the stops and properties are live locals.
        unsafe {
            let target = &self.painter.target;
            let stops = target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let brush = target.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: at(0.0, 0.0),
                    endPoint: at(end.0, end.1),
                },
                None,
                &stops,
            )?;
            brush.SetTransform(&Matrix3x2 {
                M11: bounds.w,
                M12: 0.0,
                M21: 0.0,
                M22: bounds.h,
                M31: bounds.x,
                M32: bounds.y,
            });
            brush.cast()
        }
    }

    /// The browser's logo: the dark one on a light window and the other way
    /// round, as in the approved look.
    pub fn logo(&self, x: f32, y: f32, size: f32, dark_window: bool) -> Result<()> {
        let [base, letter, fold] = if dark_window {
            [
                (0xffffff, 0xc9cbd2),
                (0x18191d, 0x101216),
                (0x4a4c54, 0x101114),
            ]
        } else {
            [
                (0x26272a, 0x09090b),
                (0xf8f8fb, 0xaeb1bd),
                (0xd7d9de, 0x868891),
            ]
        };
        let scale = size / 232.0;
        let placed = |dx: f32, dy: f32| Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: x + dx * scale,
            M32: y + dy * scale,
        };
        let tile = Area::new(1.0, 5.0, 230.0, 222.0);
        let base = self.gradient(tile, (0.28, 1.0), base.0, base.1)?;
        let ink = self.gradient(
            Area::new(0.0, 0.0, 124.0, 108.0),
            (0.45, 1.0),
            letter.0,
            letter.1,
        )?;
        let fold = self.gradient(Area::new(1.0, 50.0, 36.0, 58.0), (1.0, 0.0), fold.0, fold.1)?;
        let (letter_shape, fold_shape) = (self.shape(&LETTER, true)?, self.shape(&FOLD, true)?);
        // SAFETY: see `clear`; the transform is put back at once.
        unsafe {
            let target = &self.painter.target;
            target.SetTransform(&placed(0.0, 0.0));
            target.FillRoundedRectangle(&tile.rounded(57.0), &base);
            target.SetTransform(&placed(54.0, 62.0));
            target.FillGeometry(&letter_shape, &ink, None);
            target.FillGeometry(&fold_shape, &fold, None);
            target.SetTransform(&Matrix3x2::identity());
        }
        Ok(())
    }
}
