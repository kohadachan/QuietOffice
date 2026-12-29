use crate::{
    Document, View,
    grid::{FOOT, GRID, Grid, LEFT, NAME, NOTICE, TAB, TOP},
    word::{self, Kind, Word},
    xlsx::{Style, column},
};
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

const INK: u32 = 0x203045;
const MUTED: u32 = 0x506278;
const ACCENT: u32 = 0x087760;
const PANEL: u32 = 0xf1f5f8;
const BORDER: u32 = 0xdde4e9;
const WHITE: u32 = 0xffffff;

type Rect = D2D_RECT_F;
fn rect(l: f64, t: f64, r: f64, b: f64) -> Rect {
    Rect {
        left: l as _,
        top: t as _,
        right: r as _,
        bottom: b as _,
    }
}
pub(crate) fn brightness(c: u32) -> f32 {
    ((c >> 16) * 3 + ((c >> 8) & 255) * 6 + (c & 255)) as f32
}
#[derive(Default)]
pub(crate) struct TextInk {
    automatic: u32,
    avoid_white: bool,
    avoid_dark: bool,
}
impl TextInk {
    // A shared layout can appear over both light and dark slides. Only the
    // contribution of shapes is cached. Resolve the actual paper at draw time.
    pub fn slide(item: &crate::slides::Shape, page: &crate::slides::Slide) -> Self {
        let bg = page.bg.unwrap_or(WHITE);
        let known = item.backdrop.and_then(|(light, through)| {
            if page.bg_image.is_some() && through * (1. - page.bg_transparency) > 0.1501 {
                return None;
            }
            Some(light + through * brightness(bg))
        });
        let light = known.unwrap_or_else(|| {
            brightness(item.fmt.fill.unwrap_or(bg)) * (1. - item.fill_transparency)
                + brightness(bg) * item.fill_transparency
        });
        Self {
            automatic: if light < 1200. { WHITE } else { INK },
            avoid_white: known.is_some_and(|v| v >= 2150.),
            // A flattened table has lost the original cells' individual fills.
            avoid_dark: item.table && known.is_some_and(|v| v < 1200.),
        }
    }
    pub fn explicit(&self, ink: Option<u32>) -> Option<u32> {
        ink.filter(|&c| {
            !(self.avoid_white && word::near_white(c) || self.avoid_dark && brightness(c) < 900.)
        })
    }
}
fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (rgb >> 16) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a,
    }
}
pub struct Renderer {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    font: IDWriteTextFormat,
    surface: Option<Surface>,
}
struct Surface {
    #[cfg(not(test))]
    target: ID2D1HwndRenderTarget,
    #[cfg(test)]
    target: ID2D1RenderTarget,
    #[cfg(test)]
    bitmap: windows::Win32::Graphics::Imaging::IWICBitmap,
    brush: ID2D1SolidColorBrush,
    size: D2D_SIZE_U,
    bitmaps: BitmapCache,
}
// Bitmap resources belong to one render target and one document. Cache at
// most 32 MiB of pixel data, keeping recently drawn images at the end.
#[derive(Default)]
struct BitmapCache {
    items: Vec<(usize, usize, ID2D1Bitmap)>,
    bytes: usize,
    compact: bool,
}
impl BitmapCache {
    const MAX: usize = 32 * crate::MIB as usize;

    // If a single view would evict its own pictures on every frame, keep
    // half-size bitmaps on this surface. The document retains full detail.
    fn prepare(&mut self, visible: impl Iterator<Item = (usize, usize)>) {
        let mut seen = [false; 256];
        let mut bytes = 0;
        for (id, size) in visible {
            if !std::mem::replace(&mut seen[id], true) {
                bytes += size;
                if bytes > Self::MAX {
                    break;
                }
            }
        }
        let compact = bytes > Self::MAX;
        if self.compact != compact {
            *self = Self {
                compact,
                ..Default::default()
            };
        }
    }
    fn half_size(target: &ID2D1RenderTarget, bitmap: &ID2D1Bitmap) -> Result<ID2D1Bitmap> {
        unsafe {
            let mut size = bitmap.GetPixelSize();
            size.width = (size.width / 2).max(1);
            size.height = (size.height / 2).max(1);
            let dips = D2D_SIZE_F {
                width: size.width as f32,
                height: size.height as f32,
            };
            let preview = target.CreateCompatibleRenderTarget(
                Some(&dips),
                Some(&size),
                None,
                D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
            )?;
            preview.BeginDraw();
            preview.Clear(None);
            let area = rect(0., 0., size.width as f64, size.height as f64);
            preview.DrawBitmap(
                bitmap,
                Some(&area),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            preview.EndDraw(None, None)?;
            preview.GetBitmap()
        }
    }
    fn get(
        &mut self,
        target: &ID2D1RenderTarget,
        id: usize,
        img: &word::Picture,
    ) -> Result<ID2D1Bitmap> {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        if let Some(i) = self.items.iter().rposition(|e| e.0 == id) {
            let entry = self.items.remove(i);
            let bitmap = entry.2.clone();
            self.items.push(entry);
            return Ok(bitmap);
        }
        let bitmap = unsafe {
            target.CreateBitmap(
                D2D_SIZE_U {
                    width: img.width,
                    height: img.height,
                },
                Some(img.pixels.as_ptr().cast()),
                img.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )?
        };
        let bitmap = if self.compact {
            Self::half_size(target, &bitmap).unwrap_or(bitmap)
        } else {
            bitmap
        };
        let size = unsafe { bitmap.GetPixelSize() };
        let bytes = (size.width * size.height * 4) as usize;
        while self.bytes + bytes > Self::MAX && !self.items.is_empty() {
            self.bytes -= self.items.remove(0).1;
        }
        if bytes <= Self::MAX {
            self.items.push((id, bytes, bitmap.clone()));
            self.bytes += bytes;
        }
        Ok(bitmap)
    }
}
impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = write.CreateTextFormat(
                w!("Yu Gothic UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.,
                w!("ja-JP"),
            )?;
            font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(Self {
                factory,
                write,
                font,
                surface: None,
            })
        }
    }
    pub fn reset(&mut self) {
        self.surface = None
    }
    pub fn clear_images(&mut self) {
        if let Some(surface) = &mut self.surface {
            surface.bitmaps = BitmapCache::default();
        }
    }
    pub fn paint(
        &mut self,
        h: HWND,
        dpi: u32,
        v: &mut View,
        document: &mut Document,
    ) -> Result<()> {
        if v.width <= 0. || v.height <= 0. {
            return Ok(());
        }
        let scale = dpi as f64 / 96.;
        let size = D2D_SIZE_U {
            width: (v.width * scale).round() as u32,
            height: (v.height * scale).round() as u32,
        };
        unsafe {
            // The test viewer paints to a fixed-size WIC bitmap. Only the
            // target differs: document changes must invalidate the same cache.
            #[cfg(test)]
            if self.surface.as_ref().is_none_or(|s| s.size != size) {
                self.surface = Some(Surface::offscreen(&self.factory, size)?);
            }
            #[cfg(not(test))]
            if self.surface.is_none() {
                let target = self.factory.CreateHwndRenderTarget(
                    &D2D1_RENDER_TARGET_PROPERTIES::default(),
                    &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                        hwnd: h,
                        pixelSize: size,
                        ..Default::default()
                    },
                )?;
                let brush = target.CreateSolidColorBrush(&color(INK, 1.), None)?;
                self.surface = Some(Surface {
                    target,
                    brush,
                    size,
                    bitmaps: BitmapCache::default(),
                });
            }
            let Some(s) = self.surface.as_mut() else {
                return Ok(());
            };
            #[cfg(not(test))]
            if s.size != size {
                s.target.Resize(&size)?;
                s.size = size
            }
            s.target.SetDpi(dpi as f32, dpi as f32);
            s.target.BeginDraw();
            s.target.Clear(Some(&color(WHITE, 1.)));
            let mut canvas = Canvas {
                target: &s.target,
                brush: &s.brush,
                font: &self.font,
                write: &self.write,
                bitmaps: &mut s.bitmaps,
            };
            let extent = v.y.total();
            match document {
                Document::Excel(g) => canvas.draw_grid(v, g),
                Document::Word(w) => canvas.draw_word(v, w),
                Document::Slides(s) => canvas.draw_slides(v, s),
            }
            if v.y.total() > extent {
                v.y.bar(h, crate::SB_VERT);
            }
            s.target.EndDraw(None, None)
        }
    }
}
struct Canvas<'a> {
    bitmaps: &'a mut BitmapCache,
    target: &'a ID2D1RenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    font: &'a IDWriteTextFormat,
    write: &'a IDWriteFactory,
}
impl Canvas<'_> {
    fn fill(&self, r: Rect, rgb: u32, a: f32) {
        unsafe {
            self.brush.SetColor(&color(rgb, a));
            self.target.FillRectangle(&r, self.brush)
        }
    }
    fn border(&self, r: Rect, rgb: u32, width: f32) {
        unsafe {
            self.brush.SetColor(&color(rgb, 1.));
            self.target.DrawRectangle(&r, self.brush, width, None)
        }
    }
    fn label(&self, r: Rect, text: &str, fg: u32, center: bool, bold: bool) {
        self.text(
            r,
            text,
            Style {
                fg: Some(fg),
                align: i8::from(center),
                bold,
                ..Default::default()
            },
            false,
            1.,
            None,
        );
    }
    fn text(
        &self,
        mut r: Rect,
        text: &str,
        style: Style,
        numeric: bool,
        zoom: f64,
        overflow: Option<&dyn Fn(f32) -> f32>,
    ) {
        if text.is_empty() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        // A cell without wrapping displays one line. Its searchable and
        // copyable text retains the original line endings.
        let single;
        let text = if !style.wrap && text.contains(['\r', '\n']) {
            single = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
            single.as_str()
        } else {
            text
        };
        let original = r.right;
        let pad = (4. * zoom) as f32;
        let width = (original - r.left - 2. * pad).max(1.);
        let height = r.bottom - r.top;
        let align = match style.align {
            1 => DWRITE_TEXT_ALIGNMENT_CENTER,
            2 => DWRITE_TEXT_ALIGNMENT_TRAILING,
            0 if numeric => DWRITE_TEXT_ALIGNMENT_TRAILING,
            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
        };
        let make = |s: &str| -> Result<IDWriteTextLayout> {
            let units: Vec<_> = s.encode_utf16().collect();
            let range = DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: units.len() as u32,
            };
            unsafe {
                let layout = self
                    .write
                    .CreateTextLayout(&units, self.font, width, height)?;
                if style.bold {
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?
                }
                if zoom != 1. {
                    layout.SetFontSize((12. * zoom) as f32, range)?
                }
                if style.wrap {
                    layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?
                }
                layout.SetTextAlignment(align)?;
                Ok(layout)
            }
        };
        let Ok(mut layout) = make(text) else { return };
        unsafe {
            if !style.wrap {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut metrics).is_ok() && metrics.width > width {
                    if numeric {
                        // Like Excel, drop decimals of unformatted numbers before giving up.
                        let shorter = text
                            .parse::<f64>()
                            .ok()
                            .filter(|_| style.format == 0 && !text.contains('E'))
                            .and_then(|n| {
                                let places = text.split_once('.')?.1.len();
                                (0..places).rev().find_map(|p| {
                                    let s = format!("{n:.p$}");
                                    if s.parse() == Ok(0.) {
                                        return None;
                                    }
                                    let fit = make(&s).ok()?;
                                    let mut m = DWRITE_TEXT_METRICS::default();
                                    fit.GetMetrics(&mut m).ok()?;
                                    (m.width <= width).then_some(fit)
                                })
                            });
                        if let Some(fit) = shorter {
                            layout = fit
                        } else if let Ok(hash) = make("###") {
                            layout = hash
                        }
                    } else {
                        // Keep the start readable instead of clipping both ends.
                        let _ = layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                        if let Some(extend) = overflow {
                            r.right = extend(r.left + metrics.width + pad * 2.);
                        }
                    }
                }
            }
            self.target
                .PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            self.brush.SetColor(&color(style.fg.unwrap_or(INK), 1.));
            self.target.DrawTextLayout(
                Vector2 {
                    X: r.left + pad,
                    Y: r.top,
                },
                &layout,
                self.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
            self.target.PopAxisAlignedClip();
        }
    }
    fn picture(
        &mut self,
        id: usize,
        img: &word::Picture,
        mut area: Rect,
        crop: [f32; 4],
        transparency: f32,
    ) {
        if transparency >= 1. {
            return;
        }
        let target = self.target;
        unsafe {
            if let Ok(bitmap) = self.bitmaps.get(target, id, img) {
                let [l, t, r, b] = crop;
                let (width, height) = (1. - l - r, 1. - t - b);
                if width <= 0. || height <= 0. || l >= 1. || t >= 1. || r >= 1. || b >= 1. {
                    return;
                }
                let size = bitmap.GetSize();
                let source = Rect {
                    left: l.max(0.) * size.width,
                    top: t.max(0.) * size.height,
                    right: (1. - r.max(0.)) * size.width,
                    bottom: (1. - b.max(0.)) * size.height,
                };
                // Negative insets add transparent margins inside the frame.
                let dx = (area.right - area.left) / width;
                let dy = (area.bottom - area.top) / height;
                area.left -= l.min(0.) * dx;
                area.top -= t.min(0.) * dy;
                area.right += r.min(0.) * dx;
                area.bottom += b.min(0.) * dy;
                target.DrawBitmap(
                    &bitmap,
                    Some(&area),
                    1. - transparency,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    Some(&source),
                );
            } else {
                self.label(area, "画像（未表示）", MUTED, true, false);
            }
        }
    }
    fn rich_text(
        &self,
        layout: &IDWriteTextLayout,
        fmt: &word::Format,
        base: u32,
        paint: TextInk,
        origin: Vector2,
    ) {
        let target = self.target;
        unsafe {
            let ink = paint
                .explicit(fmt.style.font.color)
                .unwrap_or(paint.automatic);
            self.brush.SetColor(&color(ink, 1.));
            let mut tinted = false;
            for run in &fmt.runs {
                let start = run.start.max(base);
                if run.start + run.len <= start {
                    continue;
                }
                if let Some(rgb) = paint
                    .explicit(run.font.color)
                    .or_else(|| run.font.auto_color.then_some(paint.automatic))
                    && let Ok(brush) = target.CreateSolidColorBrush(&color(rgb, 1.), None)
                {
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: start - base,
                        length: run.start + run.len - start,
                    };
                    let _ = layout.SetDrawingEffect(&brush, range);
                    tinted = true;
                }
            }
            target.DrawTextLayout(origin, layout, self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            if tinted {
                // Do not retain device-specific brushes across target recreation.
                let _ = layout.SetDrawingEffect(
                    None::<&windows::core::IUnknown>,
                    DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: u32::MAX,
                    },
                );
            }
        }
    }

    fn stroke_style(&self, dash: u8) -> Option<ID2D1StrokeStyle> {
        // Alternating ink and space lengths in multiples of the stroke width.
        let pattern: &[f32] = match dash {
            1 => &[3., 1.],
            2 => &[1., 1.],
            3 => &[3., 1., 1., 1.],
            4 => &[3., 1., 1., 1., 1., 1.],
            5 => &[1., 3.],
            6 => &[4., 3.],
            7 => &[8., 3.],
            8 => &[4., 3., 1., 3.],
            9 => &[8., 3., 1., 3.],
            10 => &[8., 3., 1., 3., 1., 3.],
            _ => return None,
        };
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            miterLimit: 4.,
            ..Default::default()
        };
        unsafe {
            self.target
                .GetFactory()
                .ok()?
                .CreateStrokeStyle(&props, Some(pattern))
                .ok()
        }
    }
    fn draw_path(
        &self,
        points: &[Vector2],
        cubic: bool,
        fill: Option<D2D1_COLOR_F>,
        stroke: Option<u32>,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) -> Result<()> {
        unsafe {
            let geometry = self.target.GetFactory()?.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(
                points[0],
                if fill.is_some() {
                    D2D1_FIGURE_BEGIN_FILLED
                } else {
                    D2D1_FIGURE_BEGIN_HOLLOW
                },
            );
            if cubic {
                for control in points[1..].chunks_exact(3) {
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: control[0],
                        point2: control[1],
                        point3: control[2],
                    });
                }
            } else {
                sink.AddLines(&points[1..]);
            }
            sink.EndFigure(if fill.is_some() || points.first() == points.last() {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close()?;
            if let Some(c) = fill {
                self.brush.SetColor(&c);
                self.target.FillGeometry(&geometry, self.brush, None);
            }
            if let Some(c) = stroke {
                self.brush.SetColor(&color(c, 1.));
                self.target
                    .DrawGeometry(&geometry, self.brush, width, style);
            }
            Ok(())
        }
    }
    // Outlines already use slide coordinates. Only the local content needs this
    // transform, composed before any animated translation, zoom and scrolling.
    fn oriented(
        &mut self,
        item: &crate::slides::Shape,
        picture: bool,
        draw: impl FnOnce(&mut Self),
    ) {
        use windows_numerics::Matrix3x2;
        let t = item.transform;
        let mirror = picture && (t.flip_x || t.flip_y);
        let degrees = if !picture && t.flip_y {
            (t.degrees + 180.) % 360.
        } else {
            t.degrees
        };
        if !mirror && degrees == 0. {
            return draw(self);
        }
        let r = item.rect;
        let center = Vector2 {
            X: (r.x + r.w * 0.5) as f32,
            Y: (r.y + r.h * 0.5) as f32,
        };
        let mut local = Matrix3x2::rotation_around(degrees as f32, center);
        if mirror {
            local = Matrix3x2::scale_around(
                if t.flip_x { -1. } else { 1. },
                if t.flip_y { -1. } else { 1. },
                center,
            ) * local;
        }
        let mut old = Matrix3x2::identity();
        unsafe {
            self.target.GetTransform(&mut old);
            self.target.SetTransform(&(local * old));
            draw(self);
            self.target.SetTransform(&old);
        }
    }
    fn drawing(&mut self, item: &crate::slides::Shape, pictures: &word::Pictures) {
        let target = self.target;
        unsafe {
            let b = item.rect;
            let area = rect(b.x, b.y, b.x + b.w, b.y + b.h);
            let width = if item.weight > 0. {
                item.weight
            } else if item.path.is_empty() {
                1.
            } else {
                2.
            };
            let style = self.stroke_style(item.dash);
            let opacity = 1. - item.fill_transparency;
            if !item.path.is_empty() {
                let _ = self.draw_path(
                    &item.path,
                    item.cubic,
                    item.fmt.fill.map(|c| color(c, opacity)),
                    item.stroke,
                    width,
                    style.as_ref(),
                );
                for marker in &item.markers {
                    let (fill, stroke) = if marker.open {
                        (None, item.stroke)
                    } else {
                        (item.stroke, None)
                    };
                    let _ = self.draw_path(
                        &marker.points,
                        false,
                        fill.map(|c| color(c, 1.)),
                        stroke,
                        width,
                        None,
                    );
                }
            } else if item.ellipse {
                let ellipse = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: (area.left + area.right) * 0.5,
                        Y: (area.top + area.bottom) * 0.5,
                    },
                    radiusX: b.w as f32 * 0.5,
                    radiusY: b.h as f32 * 0.5,
                };
                if let Some(c) = item.fmt.fill {
                    self.brush.SetColor(&color(c, opacity));
                    target.FillEllipse(&ellipse, self.brush);
                }
                if let Some(c) = item.stroke {
                    self.brush.SetColor(&color(c, 1.));
                    target.DrawEllipse(&ellipse, self.brush, width, style.as_ref());
                }
            } else {
                if let Some(c) = item.fmt.fill {
                    self.fill(area, c, opacity);
                }
                if let Some(c) = item.stroke {
                    self.brush.SetColor(&color(c, 1.));
                    target.DrawRectangle(&area, self.brush, width, style.as_ref());
                }
            }
            if let Some(id) = item.image {
                self.oriented(item, true, |c| {
                    c.picture(
                        id,
                        &pictures[id],
                        area,
                        item.fmt.crop,
                        item.fmt.image_transparency,
                    )
                });
            }
        }
    }
    fn slide_shape(
        &mut self,
        item: &crate::slides::Shape,
        label: &crate::slides::Shape,
        doc: &crate::slides::Deck,
        page: &crate::slides::Slide,
        selected: bool,
    ) {
        self.drawing(item, &doc.pictures);
        let target = self.target;
        unsafe {
            if let Some(text) = &label.layout {
                let b = item.rect;
                let area = rect(b.x, b.y, b.x + b.w, b.y + b.h);
                self.oriented(item, false, |c| {
                    target.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
                    let ink = TextInk::slide(item, page);
                    c.rich_text(
                        text,
                        &label.fmt,
                        0,
                        ink,
                        Vector2 {
                            X: (b.x + label.inset) as f32,
                            Y: (b.y + label.dy) as f32,
                        },
                    );
                    target.PopAxisAlignedClip();
                    if selected {
                        c.fill(area, 0x8862ba, 0.18);
                        c.border(area, 0x7a5bb5, 1.5);
                    }
                });
            }
        }
    }
    // A single selection is also a reading aid. Paint it after all layers, using
    // the same layout without the original run brushes, even under an opaque shape.
    fn selected_slide_text(&self, item: &crate::slides::Shape) {
        let b = item.rect;
        let area = rect(b.x, b.y, b.x + b.w, b.y + b.h);
        self.fill(area, 0xf1ebff, 1.);
        if let Some(layout) = &item.layout {
            unsafe {
                self.target
                    .PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
                self.brush.SetColor(&color(INK, 1.));
                self.target.DrawTextLayout(
                    Vector2 {
                        X: (b.x + item.inset) as f32,
                        Y: (b.y + item.dy) as f32,
                    },
                    layout,
                    self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
                self.target.PopAxisAlignedClip();
            }
        } else {
            self.label(area, &item.text, INK, false, false);
        }
        self.border(area, 0x7a5bb5, 1.5);
    }
    fn draw_slides(&mut self, v: &View, doc: &crate::slides::Deck) {
        use crate::slides::GAP;
        use windows_numerics::Matrix3x2;
        if doc.pictures.image_bytes > BitmapCache::MAX {
            let ids = v.y.visible().into_iter().flat_map(|n| {
                let page = &doc.pages[n];
                let [master, layout] = page.visible_templates(&doc.templates);
                page.bg_image.into_iter().chain(
                    [master, layout, Some(page)]
                        .into_iter()
                        .flatten()
                        .flat_map(|layer| layer.items.iter().filter_map(|item| item.image)),
                )
            });
            self.bitmaps
                .prepare(ids.map(|id| (id, doc.pictures[id].pixels.len())));
        }
        let z = doc.scale(v);
        let left = doc.left(v);
        let bottom = (v.height - word::FOOT).max(0.);
        let target = self.target;
        self.fill(rect(0., 0., v.width, v.height), PANEL, 1.);
        unsafe {
            target.PushAxisAlignedClip(&rect(0., 0., v.width, bottom), D2D1_ANTIALIAS_MODE_ALIASED);
            for n in v.y.visible() {
                let page = &doc.pages[n];
                let top = v.y.edges[n] + GAP - v.y.offset;
                let matrix = Matrix3x2 {
                    M11: z as f32,
                    M22: z as f32,
                    M31: left as f32,
                    M32: top as f32,
                    ..Default::default()
                };
                target.SetTransform(&matrix);
                let paper = rect(0., 0., doc.w, doc.h);
                let bg = page.bg.unwrap_or(WHITE);
                self.fill(paper, bg, 1.);
                target.PushAxisAlignedClip(&paper, D2D1_ANTIALIAS_MODE_ALIASED);
                if let Some(id) = page.bg_image {
                    self.picture(
                        id,
                        &doc.pictures[id],
                        paper,
                        page.bg_crop,
                        page.bg_transparency,
                    );
                }
                let [master, layout] = page.visible_templates(&doc.templates);
                let mut numbers = page.numbered.iter();
                for layer in [master, layout, Some(page)].into_iter().flatten() {
                    let content = std::ptr::eq(layer, page);
                    let playback = doc.playback.as_ref().filter(|p| content && p.page == n);
                    let mut index = 0;
                    // Generated chart or diagram shapes animate together as one object.
                    for items in layer
                        .items
                        .chunk_by(|a, b| playback.is_none() || a.object == b.object)
                    {
                        let first = index;
                        index += items.len();
                        let (opacity, dx, dy) =
                            playback.map_or((1., 0., 0.), |p| page.frame(items[0].object, p.ms));
                        if opacity <= 0. {
                            continue;
                        }
                        if dx != 0. || dy != 0. {
                            let mut moved = matrix;
                            moved.M31 += dx * (doc.w * z) as f32;
                            moved.M32 += dy * (doc.h * z) as f32;
                            target.SetTransform(&moved);
                        }
                        let fade = if opacity < 1. {
                            target.CreateLayer(None).ok()
                        } else {
                            None
                        };
                        if let Some(f) = &fade {
                            target.PushLayer(
                                &D2D1_LAYER_PARAMETERS {
                                    contentBounds: paper,
                                    opacity,
                                    maskTransform: Matrix3x2::identity(),
                                    ..Default::default()
                                },
                                f,
                            );
                        }
                        for (i, item) in items.iter().enumerate() {
                            if !content && item.placeholder.is_some() {
                                continue;
                            }
                            let selected = content
                                && doc.selection.is_some_and(|(a, b)| {
                                    a != b && (a.min(b)..=a.max(b)).contains(&(n, first + i))
                                });
                            let label = if item.number_fields.is_empty() {
                                item
                            } else {
                                numbers.next().unwrap_or(item)
                            };
                            self.slide_shape(item, label, doc, page, selected);
                        }
                        if fade.is_some() {
                            target.PopLayer();
                        }
                        if dx != 0. || dy != 0. {
                            target.SetTransform(&matrix);
                        }
                    }
                }
                if let Some(((p, i), end)) = doc.selection
                    && p == n
                    && end == (p, i)
                    && let Some(item) = page.items.get(i)
                {
                    self.oriented(item, false, |c| c.selected_slide_text(item));
                }
                target.PopAxisAlignedClip();
                self.border(paper, BORDER, 1.);
            }
            target.SetTransform(&Matrix3x2::identity());
            target.PopAxisAlignedClip();
        }
        let n = doc.current(v);
        let omitted = doc.pages[n].omitted;
        let status = if !v.message.is_empty() {
            v.message.as_str()
        } else if let Some(p) = doc.playback.as_ref().filter(|p| p.page == n) {
            if p.ms < p.end {
                "再生中　Esc で静止表示"
            } else {
                "再生終了　Space で再生　Esc で静止表示"
            }
        } else if doc.selection.is_some_and(|(a, b)| a == b && a.0 == n) {
            "選択した文字を手前に表示中　Ctrl+C でコピー　Esc で解除"
        } else if !doc.pages[n].effects.is_empty() {
            if omitted {
                "一部未表示　Space で再生"
            } else {
                "Space でアニメーションを再生"
            }
        } else if omitted {
            "一部の要素は未表示です"
        } else {
            "文字枠をクリックして手前に表示　Ctrl+C でコピー"
        };
        self.label(
            rect(10., bottom, 146., v.height),
            &format!("スライド {} / {}", n + 1, doc.pages.len()),
            INK,
            false,
            true,
        );
        self.label(
            rect(150., bottom, v.width - 65., v.height),
            status,
            if omitted { 0x815519 } else { MUTED },
            false,
            false,
        );
        self.label(
            rect(v.width - 62., bottom, v.width, v.height),
            &format!("{:.0}%", v.zoom * 100.),
            MUTED,
            true,
            false,
        );
    }

    fn draw_word(&mut self, v: &View, doc: &Word) {
        use windows_numerics::Matrix3x2;
        let z = v.zoom;
        if doc.pictures.image_bytes > BitmapCache::MAX {
            self.bitmaps
                .prepare(doc.visible(v).filter_map(|p| match doc.rows[p.row].kind {
                    Kind::Image(id) => Some((id, doc.pictures[id].pixels.len())),
                    _ => None,
                }));
        }
        let paper = v.x.total() / z;
        let left = doc.origin(v);
        let right = left + paper;
        let bottom = (v.height - word::FOOT).max(0.);
        self.fill(rect(0., 0., v.width, v.height), PANEL, 1.);
        let target = self.target;
        unsafe {
            target.PushAxisAlignedClip(&rect(0., 0., v.width, bottom), D2D1_ANTIALIAS_MODE_ALIASED);
            target.SetTransform(&Matrix3x2 {
                M11: z as f32,
                M22: z as f32,
                ..Default::default()
            });
            self.fill(rect(left, 0., right, bottom / z), WHITE, 1.);
            let start = doc
                .breaks
                .partition_point(|&cut| (cut + word::GAP) * z <= v.y.offset);
            for &cut in &doc.breaks[start..] {
                let y = cut - v.y.offset / z;
                if y >= bottom / z {
                    break;
                }
                self.fill(rect(left, y, right, y + word::GAP), PANEL, 1.);
            }
            for p in doc.visible(v) {
                let i = p.row;
                let row = &doc.rows[i];
                let x0 = left + p.x;
                let top = p.y - v.y.offset / z;
                let area = rect(x0, top, x0 + p.width, top + p.height);
                target.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
                if let Kind::Image(id) = row.kind {
                    self.picture(
                        id,
                        &doc.pictures[id],
                        area,
                        row.formats[0].crop,
                        row.formats[0].image_transparency,
                    );
                } else {
                    let fg = match row.kind {
                        Kind::Heading(_) => 0x604398,
                        Kind::Notice => 0x815519,
                        _ => INK,
                    };
                    let table = row.kind == Kind::Table;
                    let indices = if table {
                        0..row.layouts.len()
                    } else {
                        p.layout..p.layout + 1
                    };
                    for j in indices {
                        let layout = &row.layouts[j];
                        let fmt = &row.formats[if table { j } else { 0 }];
                        let x = x0 + fmt.x;
                        let width = if table { fmt.width } else { p.width };
                        if let Some(fill) = fmt.fill {
                            self.fill(rect(x, top, x + width, top + p.height), fill, 1.);
                        }
                        if table {
                            self.border(rect(x, top, x + width, top + p.height), BORDER, 1.);
                        }
                        if let Some(layout) = layout {
                            self.rich_text(
                                layout,
                                fmt,
                                p.base,
                                TextInk {
                                    automatic: if fmt.fill.is_some_and(|c| brightness(c) < 1200.) {
                                        WHITE
                                    } else {
                                        fg
                                    },
                                    ..Default::default()
                                },
                                Vector2 {
                                    X: (if table { x + fmt.left() } else { x0 + p.dx }) as f32,
                                    Y: (top + if table { fmt.top() } else { p.dy }) as f32,
                                },
                            );
                        }
                    }
                }
                if doc
                    .selection
                    .is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&i))
                {
                    self.fill(area, 0x7a5bb5, 0.16);
                    self.fill(rect(x0, top, x0 + 3., top + p.height), 0x7a5bb5, 1.);
                }
                target.PopAxisAlignedClip();
            }
            target.SetTransform(&Matrix3x2::identity());
            target.PopAxisAlignedClip();
        }
        let status = if !v.message.is_empty() {
            v.message.as_str()
        } else if doc.omitted {
            "一部の内容は未表示です"
        } else {
            "段落を選択して Ctrl+C でコピー"
        };
        self.label(
            rect(8., bottom, v.width - 65., v.height),
            status,
            if doc.omitted { 0x815519 } else { MUTED },
            false,
            false,
        );
        self.label(
            rect(v.width - 62., bottom, v.width, v.height),
            &format!("{:.0}%", 100. * z),
            MUTED,
            true,
            false,
        );
    }
    fn draw_grid(&mut self, v: &mut View, grid: &mut Grid) {
        let (w, h) = (v.width, v.height);
        let Some(sheet) = grid.sheets.get(grid.active) else {
            self.label(rect(0., 0., w, h), &v.message, MUTED, true, false);
            return;
        };
        let x = |i: usize| LEFT + v.x.edges[i] - v.x.offset;
        let y = |i: usize| GRID + v.y.edges[i] - v.y.offset;
        let bottom = h - FOOT;
        let rows = v.y.visible();
        let cols = v.x.visible();
        let bounds = |r, c| rect(x(c), y(r), x(c + 1), y(r + 1));
        if w > LEFT && bottom > GRID {
            unsafe {
                self.target
                    .PushAxisAlignedClip(&rect(LEFT, GRID, w, bottom), D2D1_ANTIALIAS_MODE_ALIASED)
            }
            // Merge ranges are sorted by top row and never overlap. Sweep
            // them once so even a merge left of the viewport stops overflow.
            let mut pending = sheet.merges.iter().copied().peekable();
            let mut spans = Vec::<(usize, usize, usize)>::new();
            for &r in &rows {
                spans.retain(|&(_, _, end)| end >= r);
                let previous_count = spans.len();
                while let Some(((_, left), (end, right))) = pending.next_if(|m| m.0.0 <= r) {
                    if end >= r && x(left) < w && x(left) < x(right + 1) {
                        spans.push((left, right, end));
                    }
                }
                if spans.len() != previous_count {
                    // Disjoint ranges have the same ordering by left and right.
                    spans.sort_unstable();
                }
                for &c in &cols {
                    let b = bounds(r, c);
                    if let Some(bg) = sheet.cells.get(&(r, c)).and_then(|cell| cell.style.bg) {
                        self.fill(b, bg, 1.)
                    }
                    self.border(b, BORDER, 0.8);
                }
                // Text may flow into the visible columns from a cell to the left.
                // Only the nearest visible nonempty source can reach this viewport.
                let first = cols.first().copied().unwrap_or_default();
                let before = spans.partition_point(|&(left, _, _)| left < first);
                let start = spans[..before]
                    .last()
                    .map_or(0, |&(_, right, _)| (right + 1).min(first));
                let previous = sheet
                    .cells
                    .range((r, start)..(r, first))
                    .rev()
                    .find(|((_, c), cell)| !cell.text.is_empty() && x(*c) < x(*c + 1))
                    .filter(|(_, cell)| !cell.numeric && !cell.style.wrap)
                    .map(|(&(_, c), _)| (0, c));
                let visible = cols.iter().enumerate().map(|(i, &c)| (i + 1, c));
                for (next_index, c) in previous.into_iter().chain(visible) {
                    if let Some(cell) = sheet.cells.get(&(r, c))
                        && !cell.text.is_empty()
                    {
                        // Merged labels are drawn once, with the full merged width.
                        let next = spans.partition_point(|&(_, right, _)| right < c);
                        let stop = spans.get(next).map_or(usize::MAX, |s| s.0);
                        if stop <= c {
                            continue;
                        }
                        // Only hide grid lines actually crossed by the text.
                        // Keep the background of each neighbouring empty cell.
                        let extend = |limit: f32| {
                            let mut edge = x(c + 1);
                            let mut bg = cell.style.bg.unwrap_or(WHITE);
                            for &next in &cols[next_index..] {
                                if next >= stop || edge >= f64::from(limit) {
                                    break;
                                }
                                let neighbour = sheet.cells.get(&(r, next));
                                if neighbour.is_some_and(|n| !n.text.is_empty()) {
                                    break;
                                }
                                let next_bg = neighbour.and_then(|n| n.style.bg).unwrap_or(WHITE);
                                let (top, bottom) = (y(r) + 0.5, y(r + 1) - 0.5);
                                self.fill(rect(edge - 1., top, edge, bottom), bg, 1.);
                                self.fill(rect(edge, top, edge + 1., bottom), next_bg, 1.);
                                bg = next_bg;
                                edge = x(next + 1);
                            }
                            (edge as f32).min(limit)
                        };
                        self.text(
                            bounds(r, c),
                            &cell.text,
                            cell.style,
                            cell.numeric,
                            v.zoom,
                            Some(&extend),
                        );
                    }
                }
            }
            let ((r, c), (u, d)) = grid.area();
            let selection = rect(x(c), y(r), x(d + 1), y(u + 1));
            for &((t, l), (b, k)) in &sheet.merges {
                if y(t) >= bottom {
                    break;
                }
                if y(b + 1) <= GRID
                    || x(k + 1) <= LEFT
                    || x(l) >= w
                    || x(l) == x(k + 1)
                    || y(t) == y(b + 1)
                {
                    continue;
                }
                let area = rect(x(l), y(t), x(k + 1), y(b + 1));
                let cell = sheet.cells.get(&(t, l));
                self.fill(area, cell.and_then(|a| a.style.bg).unwrap_or(WHITE), 1.);
                self.border(area, BORDER, 1.);
                if let Some(cell) = cell {
                    // Tall merges often hold vertical labels; wrap them to keep all text visible.
                    let style = Style {
                        wrap: cell.style.wrap || (b > t && !cell.numeric),
                        ..cell.style
                    };
                    self.text(area, &cell.text, style, cell.numeric, v.zoom, None)
                }
            }
            let visible = sheet.objects.iter().filter_map(|object| {
                let mut b = object.bounds(v);
                b.x += LEFT - v.x.offset;
                b.y += GRID - v.y.offset;
                (b.w > 0.
                    && b.h > 0.
                    && b.x < w
                    && b.y < bottom
                    && b.x + b.w > LEFT
                    && b.y + b.h > GRID)
                    .then_some((object, b))
            });
            if grid.pictures.image_bytes > BitmapCache::MAX {
                self.bitmaps.prepare(
                    visible.clone().filter_map(|(o, _)| {
                        o.image.map(|id| (id, grid.pictures[id].pixels.len()))
                    }),
                );
            }
            for (object, b) in visible {
                let mut item = crate::slides::Shape {
                    rect: b,
                    image: object.image,
                    stroke: object.stroke,
                    weight: object.weight * v.zoom as f32,
                    ..Default::default()
                };
                item.fmt.fill = object.fill;
                item.fmt.crop = object.crop;
                item.fmt.image_transparency = object.transparency;
                if object.geometry.place(&mut item, &[]).is_ok() {
                    self.drawing(&item, &grid.pictures);
                }
            }
            for (i, shape) in sheet.shapes.iter().enumerate() {
                let left = LEFT + v.x.coordinate(shape.start.1) - v.x.offset;
                let right =
                    (LEFT + v.x.coordinate(shape.end.1) - v.x.offset).max(left + 26. * v.zoom);
                let top = GRID + v.y.coordinate(shape.start.0) - v.y.offset;
                let height = v.y.coordinate(shape.end.0) - v.y.coordinate(shape.start.0);
                let cached = &mut grid.shape_heights[i];
                let estimate = if *cached > 0. {
                    *cached
                } else {
                    height.max((shape.text.len() + 1) as f64 * 40. * v.zoom)
                };
                if left >= w || right <= LEFT || top >= bottom || top + estimate <= GRID {
                    continue;
                }
                let pad = 3. * v.zoom;
                let units: Vec<_> = shape.text.encode_utf16().collect();
                unsafe {
                    let Ok(layout) = self.write.CreateTextLayout(
                        &units,
                        self.font,
                        (right - left - 2. * pad) as f32,
                        1.,
                    ) else {
                        continue;
                    };
                    let range = DWRITE_TEXT_RANGE {
                        startPosition: 0,
                        length: units.len() as u32,
                    };
                    let _ = layout.SetFontSize((12. * v.zoom) as f32, range);
                    let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK);
                    let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                    if *cached == 0. {
                        let mut metrics = DWRITE_TEXT_METRICS::default();
                        if layout.GetMetrics(&mut metrics).is_err() {
                            continue;
                        }
                        *cached = height.max(metrics.height.ceil() as f64 + 2. * pad);
                        v.y.extent = v.y.extent.max(top - GRID + v.y.offset + *cached);
                    }
                    if top + *cached <= GRID {
                        continue;
                    }
                    let area = rect(left, top, right, top + *cached);
                    if shape.boxed {
                        self.fill(area, WHITE, 1.);
                        self.border(area, BORDER, 1.);
                    }
                    if grid.found_shape == i + 1 {
                        self.border(area, ACCENT, 2.)
                    }
                    let _ = layout.SetMaxHeight((*cached - 2. * pad) as f32);
                    self.brush.SetColor(&color(INK, 1.));
                    self.target.DrawTextLayout(
                        Vector2 {
                            X: (left + pad) as f32,
                            Y: (top + pad) as f32,
                        },
                        &layout,
                        self.brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }
            self.fill(selection, ACCENT, 0.10);
            self.border(selection, ACCENT, 2.);
            unsafe { self.target.PopAxisAlignedClip() }
        }
        self.fill(rect(0., TOP, w, GRID), PANEL, 1.);
        self.fill(rect(0., GRID, LEFT, bottom.max(GRID)), PANEL, 1.);
        for &c in &cols {
            let r = rect(x(c), TOP, x(c + 1), GRID);
            self.border(r, BORDER, 1.);
            self.label(r, &column(c), MUTED, true, true);
        }
        for &r in &rows {
            let b = rect(0., y(r), LEFT, y(r + 1));
            self.border(b, BORDER, 1.);
            self.label(b, &(r + 1).to_string(), MUTED, true, false);
        }
        self.fill(rect(0., TOP, LEFT, GRID), PANEL, 1.);
        self.fill(rect(0., 0., w, TOP), WHITE, 1.);
        let (row, col) = grid.anchor;
        self.label(
            rect(0., 0., NAME, TOP),
            &format!("{}{}", column(col), row + 1),
            ACCENT,
            true,
            true,
        );
        let value = grid
            .selected_shape_text()
            .map_or_else(|| sheet.plain(grid.anchor), Into::into)
            .replace(['\r', '\n', '\t'], " ");
        if v.message.is_empty() && w > NAME + 12. {
            // Shift+Left/Right pans the single-line value without moving the grid.
            let line: Vec<_> = value.encode_utf16().collect();
            unsafe {
                if let Ok(layout) = self.write.CreateTextLayout(
                    &line,
                    self.font,
                    (w - NAME - 12.) as f32,
                    TOP as f32,
                ) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = layout.GetMetrics(&mut m);
                    grid.pan = grid
                        .pan
                        .clamp(0., (m.width as f64 - (w - NAME - 12.)).max(0.));
                    self.target.PushAxisAlignedClip(
                        &rect(NAME + 4., 0., w, TOP),
                        D2D1_ANTIALIAS_MODE_ALIASED,
                    );
                    self.brush.SetColor(&color(INK, 1.));
                    self.target.DrawTextLayout(
                        Vector2 {
                            X: (NAME + 8. - grid.pan) as f32,
                            Y: 0.,
                        },
                        &layout,
                        self.brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                    );
                    self.target.PopAxisAlignedClip();
                }
            }
        } else {
            self.label(rect(NAME + 4., 0., w, TOP), &v.message, INK, false, false);
        }
        self.fill(rect(0., bottom, w, h), PANEL, 1.);
        self.label(rect(0., bottom, LEFT / 2., h), "‹", MUTED, true, true);
        self.label(rect(LEFT / 2., bottom, LEFT, h), "›", MUTED, true, true);
        for (i, s) in grid
            .sheets
            .iter()
            .enumerate()
            .skip(grid.first)
            .take(grid.tabs(v))
        {
            let left = LEFT + TAB * (i - grid.first) as f64;
            let tab = rect(left, bottom, left + TAB, h);
            let active = grid.active == i;
            if active {
                self.fill(tab, WHITE, 1.);
                self.fill(rect(left, bottom, left + TAB, bottom + 3.), ACCENT, 1.)
            }
            let name = if s.hidden {
                format!("（非表示）{}", s.name)
            } else {
                s.name.clone()
            };
            self.label(
                tab,
                &name,
                if active { ACCENT } else { MUTED },
                true,
                active,
            );
        }
        if sheet.drawings {
            let r = if w >= LEFT + TAB + NOTICE {
                rect(w - NOTICE, bottom, w, h)
            } else {
                rect((w - NOTICE).max(0.), TOP, w, GRID)
            };
            self.fill(r, 0xfff4da, 1.);
            self.label(r, "一部の図や画像は未表示", 0x815519, true, false);
        }
    }
}

#[cfg(test)]
pub(crate) fn offscreen(doc: &Word, v: &View) -> Result<Vec<u8>> {
    offscreen_with(v, |c| c.draw_word(v, doc))
}
#[cfg(test)]
pub(crate) fn offscreen_slides(doc: &crate::slides::Deck, v: &View) -> Result<Vec<u8>> {
    offscreen_with(v, |c| c.draw_slides(v, doc))
}
#[cfg(test)]
impl Surface {
    fn offscreen(factory: &ID2D1Factory, size: D2D_SIZE_U) -> Result<Self> {
        use windows::Win32::{Graphics::Imaging::*, System::Com::*};
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                size.width,
                size.height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = factory
                .CreateWicBitmapRenderTarget(&bitmap, &D2D1_RENDER_TARGET_PROPERTIES::default())?;
            let brush = target.CreateSolidColorBrush(&color(INK, 1.), None)?;
            Ok(Self {
                bitmap,
                target,
                brush,
                size,
                bitmaps: BitmapCache::default(),
            })
        }
    }
    fn pixels(&self) -> Result<Vec<u8>> {
        let stride = self.size.width * 4;
        let mut pixels = vec![0; stride as usize * self.size.height as usize];
        unsafe {
            self.bitmap
                .CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        }
        Ok(pixels)
    }
}

#[cfg(test)]
impl Renderer {
    pub(crate) fn save_test_frame(&self) {
        use std::io::Write;
        if let Some(s) = &self.surface
            && let Ok(bytes) = s.pixels()
            && let Ok(mut file) = std::fs::File::create_new("frame.bgra")
        {
            let _ = file.write_all(&bytes);
        }
    }
}

#[cfg(test)]
fn offscreen_with(v: &View, draw: impl FnOnce(&mut Canvas)) -> Result<Vec<u8>> {
    use windows::Win32::System::Com::*;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = (|| {
            let renderer = Renderer::new()?;
            let mut s = Surface::offscreen(
                &renderer.factory,
                D2D_SIZE_U {
                    width: v.width as u32,
                    height: v.height as u32,
                },
            )?;
            s.target.SetDpi(96., 96.);
            s.target.BeginDraw();
            draw(&mut Canvas {
                target: &s.target,
                brush: &s.brush,
                write: &renderer.write,
                font: &renderer.font,
                bitmaps: &mut s.bitmaps,
            });
            s.target.EndDraw(None, None)?;
            s.pixels()
        })();
        CoUninitialize();
        result
    }
}

#[test]
fn cached_images_belong_to_one_document_and_one_surface() {
    let v = View {
        width: 32.,
        height: 32.,
        zoom: 1.,
        ..Default::default()
    };
    let pixels = offscreen_with(&v, |c| {
        let mut p = word::Picture {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 255, 255],
        };
        let a = c.bitmaps.get(c.target, 0, &p).unwrap();
        let b = c.bitmaps.get(c.target, 0, &p).unwrap();
        assert_eq!(a, b);
        assert_eq!(c.bitmaps.bytes, 4);
        c.picture(0, &p, rect(0., 0., 16., 32.), [0.; 4], 0.);
        *c.bitmaps = BitmapCache::default();
        p.pixels = vec![0, 255, 0, 255];
        c.picture(0, &p, rect(16., 0., 32., 32.), [0.; 4], 0.);
        assert_ne!(a, c.bitmaps.get(c.target, 0, &p).unwrap());
    })
    .unwrap();
    assert_eq!(&pixels[32..36], &[0, 0, 255, 255]);
    assert_eq!(&pixels[96..100], &[0, 255, 0, 255]);
}

#[test]
fn many_visible_photos_reuse_bitmaps_under_the_same_cache_limit() {
    let v = View {
        width: 32.,
        height: 32.,
        zoom: 1.,
        ..Default::default()
    };
    let p = word::Picture {
        width: 1600,
        height: 1200,
        pixels: vec![255; 1600 * 1200 * 4],
    };
    let px = offscreen_with(&v, |c| {
        let ids = || (0..5).map(|i| (i, p.pixels.len()));
        c.bitmaps.prepare(ids());
        let first: Vec<_> = ids()
            .map(|(id, _)| c.bitmaps.get(c.target, id, &p).unwrap())
            .collect();
        assert_eq!(c.bitmaps.bytes, 5 * 800 * 600 * 4);
        c.bitmaps.prepare(ids());
        for (id, _) in ids() {
            assert_eq!(first[id], c.bitmaps.get(c.target, id, &p).unwrap());
        }
        c.picture(0, &p, rect(0., 0., 32., 32.), [0.; 4], 0.);
        c.bitmaps.prepare((0..10).map(|_| (1, p.pixels.len())));
        assert_eq!(
            unsafe { c.bitmaps.get(c.target, 1, &p).unwrap().GetPixelSize() }.width,
            1600
        );
    })
    .unwrap();
    assert_eq!(px[0..4], [255; 4]);
}

#[test]
fn horizontally_scrolled_grid_keeps_overflow_text_until_the_next_occupied_cell() {
    let surface = View {
        width: 360.,
        height: 160.,
        zoom: 1.,
        ..Default::default()
    };
    let mut v = View {
        width: surface.width,
        height: surface.height,
        zoom: 1.,
        ..Default::default()
    };
    v.x.page = surface.width - LEFT;
    v.y.page = surface.height - GRID - FOOT;
    let mut sheet = crate::xlsx::Sheet {
        width: 10.,
        height: 18.,
        ..Default::default()
    };
    let make = |text: &str| crate::xlsx::Cell {
        text: text.into(),
        numeric: false,
        style: Style {
            fg: Some(0xff0000),
            ..Default::default()
        },
    };
    sheet.cells.insert((0, 0), make(&"MMMMM".repeat(9)));
    sheet.cells.insert((0, 3), make("X"));
    let mut grid = Grid::from(vec![sheet]);
    grid.start(&mut v);
    v.x.offset = 80.;
    assert_eq!(v.x.visible()[0], 1);
    let pixels = offscreen_with(&surface, |c| c.draw_grid(&mut v, &mut grid)).unwrap();
    let red = |a: usize, b: usize| {
        pixels
            .chunks_exact(360 * 4)
            .skip(45)
            .take(22)
            .flat_map(|line| line[a * 4..b * 4].chunks_exact(4))
            .filter(|p| p[2] > 140 && p[1] < 80 && p[0] < 80)
            .count()
    };
    assert!(red(55, 170) > 50);
    assert_eq!(red(225, 355), 0);
}

#[cfg(test)]
fn grid_first_row(text: &str, a: Style, b: Style) -> (Vec<u8>, String) {
    let view = || View {
        width: 360.,
        height: 200.,
        zoom: 1.,
        ..Default::default()
    };
    let mut v = view();
    let mut sheet = crate::xlsx::Sheet {
        width: 12.,
        height: 36.,
        size: (2, 2),
        ..Default::default()
    };
    for (col, label, style) in [(0, text, a), (1, "", b)] {
        sheet.cells.insert(
            (0, col),
            crate::xlsx::Cell {
                text: label.into(),
                numeric: false,
                style,
            },
        );
    }
    let mut grid = Grid::from(vec![sheet]);
    grid.start(&mut v);
    grid.resize(&mut v);
    let tsv = String::from_utf16(&grid.tsv().unwrap()).unwrap();
    grid.mouse(&mut v, 60., 105., true);
    let pixels = offscreen_with(&view(), |c| {
        c.fill(rect(0., 0., 360., 200.), WHITE, 1.);
        c.draw_grid(&mut v, &mut grid);
    })
    .unwrap();
    (pixels[45 * 360 * 4..91 * 360 * 4].to_vec(), tsv)
}

#[test]
fn excel_overflow_does_not_repaint_the_next_cells_fill() {
    let red = Style {
        bg: Some(0xff0000),
        ..Default::default()
    };
    for (a, b, expected) in [
        (red, Style::default(), [255, 255, 255]),
        (Style::default(), red, [0, 0, 255]),
    ] {
        let (pixels, _) = grid_first_row(&"MMMM".repeat(8), a, b);
        for x in 136..210 {
            assert_eq!(pixels[4 * (2 * 360 + x)..][..3], expected);
        }
        let ink = pixels
            .chunks_exact(360 * 4)
            .flat_map(|line| line[136 * 4..210 * 4].chunks_exact(4))
            .filter(|p| p[2] < 120)
            .count();
        assert!(ink > 15);
    }
}

#[test]
fn excel_unwrapped_line_breaks_display_as_spaces_and_remain_in_copy() {
    let draw = |s: &str, wrap| {
        grid_first_row(
            s,
            Style {
                wrap,
                ..Default::default()
            },
            Style::default(),
        )
    };
    let single = draw("東京 大阪", false).0;
    for br in ["\n", "\r", "\r\n"] {
        let s = format!("東京{br}大阪");
        let (line, copy) = draw(&s, false);
        assert_eq!(copy, format!("\"{s}\""));
        assert!(line == single);
        let wrapped = draw(&s, true).0;
        let rows = |pixels: &[u8]| {
            pixels
                .chunks_exact(360 * 4)
                .filter(|line| line[52 * 4..126 * 4].chunks_exact(4).any(|p| p[2] < 120))
                .count()
        };
        assert!(rows(&line) > 4 && rows(&wrapped) > rows(&line) + 4);
    }
}

#[test]
fn excel_text_stops_at_empty_or_vertical_merges_even_when_scrolled() {
    use crate::xlsx::{Cell, Sheet};
    let view = || View {
        width: 360.,
        height: 180.,
        zoom: 1.,
        ..Default::default()
    };
    for (range, first_free) in [(((0, 1), (1, 1)), 2), (((1, 1), (1, 2)), 3)] {
        let mut sheet = Sheet {
            width: 10.,
            height: 18.,
            merges: vec![range],
            ..Default::default()
        };
        if first_free == 2 {
            sheet.cells.insert(
                (0, 1),
                Cell {
                    text: "見出し".into(),
                    numeric: false,
                    style: Style::default(),
                },
            );
        }
        sheet.cells.insert(
            (1, 0),
            Cell {
                text: "M".repeat(48),
                numeric: false,
                style: Style {
                    fg: Some(0xff0000),
                    ..Default::default()
                },
            },
        );
        let mut grid = Grid::from(vec![sheet]);
        let mut v = view();
        grid.start(&mut v);
        grid.resize(&mut v);
        for offset in [0, 70 * first_free] {
            v.x.offset = offset as f64;
            let pixels = offscreen_with(&view(), |c| c.draw_grid(&mut v, &mut grid)).unwrap();
            let red = |x: usize| {
                pixels
                    .chunks_exact(360 * 4)
                    .skip(69)
                    .take(22)
                    .flat_map(|row| row[x * 4..].chunks_exact(4))
                    .filter(|p| p[2] > 140 && p[1] < 80 && p[0] < 80)
                    .count()
            };
            if offset == 0 {
                assert!(red(50) > 25);
            }
            assert_eq!(red(50 + 70 * first_free - offset), 0);
        }
    }
}
