mod flow;
use crate::{LARGE, MIB, View};
pub(crate) use flow::Typesetter;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::{
    Win32::{
        Graphics::{DirectWrite::*, Imaging::*},
        System::Com::*,
    },
    core::w,
};

pub(crate) const WIDTH: f64 = 672.;
pub(crate) const PAD: f64 = 22.;
pub(crate) const FOOT: f64 = 24.;
pub(crate) const MAX_TEXT: usize = 4 * 1024 * 1024;
pub(crate) const MAX_CELLS: usize = 25000;

pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
impl Picture {
    fn decode(data: &[u8], budget: usize) -> windows::core::Result<Option<Self>> {
        let format = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            GUID_ContainerFormatPng
        } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
            GUID_ContainerFormatJpeg
        } else {
            return Ok(None);
        };
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(data)?;
            let decoder = factory.CreateDecoder(&format, &GUID_VendorMicrosoft)?;
            decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height)?;
            if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
                return Ok(None);
            }
            // Decode photographic originals at viewer resolution. Keep the
            // original dimension guard and the document's total pixel budget.
            let scale = (1600. / width.max(height) as f64)
                .min((budget as f64 / (width * height * 4) as f64).sqrt());
            if scale < 1. {
                width = ((width as f64 * scale) as u32).max(1);
                height = ((height as f64 * scale) as u32).max(1);
            }
            let size = (width * height * 4) as usize;
            if size > budget {
                return Ok(None);
            }
            let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame)?;
            let mut pixels = vec![0; size];
            if scale < 1. {
                let scaler = factory.CreateBitmapScaler()?;
                scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant)?;
                scaler.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
            } else {
                source.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
            }
            Ok(Some(Self {
                width,
                height,
                pixels,
            }))
        }
    }
    pub fn size(&self) -> (f64, f64) {
        let (w, h) = (self.width as f64, self.height as f64);
        let scale = 1f64.min(WIDTH / w).min(1000. / h);
        (w * scale, h * scale)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Paragraph,
    Heading(u8),
    Table,
    Image(usize),
    Notice,
}
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Font {
    pub family: Option<std::sync::Arc<str>>,
    pub color: Option<u32>,
    pub auto_color: bool,
    pub size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub hidden: Option<bool>,
}
impl Font {
    pub fn inherit(&mut self, base: Self) {
        if self.family.is_none() {
            self.family = base.family;
        }
        if self.color.is_none() && !self.auto_color {
            self.color = base.color;
            self.auto_color = base.auto_color;
        }
        self.size = self.size.or(base.size);
        self.bold = self.bold.or(base.bold);
        self.italic = self.italic.or(base.italic);
        self.underline = self.underline.or(base.underline);
        self.strike = self.strike.or(base.strike);
        self.hidden = self.hidden.or(base.hidden);
    }
    pub fn half_points(n: usize) -> Option<f32> {
        (2..=400).contains(&n).then_some(n as f32 * 2. / 3.)
    }
    fn apply(
        &self,
        layout: &IDWriteTextLayout,
        start: u32,
        length: u32,
    ) -> windows::core::Result<()> {
        let range = DWRITE_TEXT_RANGE {
            startPosition: start,
            length,
        };
        unsafe {
            if let Some(family) = &self.family {
                layout.SetFontFamilyName(
                    windows::core::PCWSTR(crate::wide_null(family).as_ptr()),
                    range,
                )?;
            }
            if let Some(sz) = self.size {
                layout.SetFontSize(sz, range)?
            }
            if let Some(b) = self.bold {
                layout.SetFontWeight(
                    if b {
                        DWRITE_FONT_WEIGHT_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    range,
                )?
            }
            if let Some(b) = self.italic {
                layout.SetFontStyle(
                    if b {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    },
                    range,
                )?
            }
            if let Some(b) = self.underline {
                layout.SetUnderline(b, range)?
            }
            if let Some(b) = self.strike {
                layout.SetStrikethrough(b, range)?
            }
        }
        Ok(())
    }
}
#[derive(Clone, Default)]
pub(crate) struct ParagraphStyle {
    pub align: Option<Align>,
    pub shading: Option<u32>,
    pub auto_shading: bool,
    pub before: Option<f64>,
    pub after: Option<f64>,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub font: Font,
}
impl ParagraphStyle {
    pub fn inherit(&mut self, base: Self) {
        self.align = self.align.or(base.align);
        if self.shading.is_none() && !self.auto_shading {
            self.shading = base.shading;
            self.auto_shading = base.auto_shading;
        }
        self.before = self.before.or(base.before);
        self.after = self.after.or(base.after);
        self.left = self.left.or(base.left);
        self.right = self.right.or(base.right);
        self.font.inherit(base.font);
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone)]
pub(crate) struct Run {
    pub start: u32,
    pub len: u32,
    pub font: Font,
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum CellFlow {
    #[default]
    Horizontal,
    DownThenLeft,
    DownThenRight,
    UpThenRight,
}
#[derive(Default)]
pub(crate) struct Format {
    pub style: ParagraphStyle,
    pub runs: Vec<Run>,
    pub width: f64,
    pub x: f64,
    pub fill: Option<u32>,
    pub image: Option<(f64, f64)>,
    pub crop: [f32; 4],
    pub image_transparency: f32,
    pub new_page: bool,
    pub new_column: bool,
    pub anchor: Option<Box<Anchor>>,
    pub cell_flow: CellFlow,
    pub table_attachment: bool,
}
impl Format {
    // Images in table cells are emitted before the text of the row. The
    // first visible item carries the row's break, exactly once.
    pub fn take_break_from(&mut self, from: &mut Format) {
        self.new_page |= std::mem::take(&mut from.new_page);
        self.new_column |= std::mem::take(&mut from.new_column);
    }
    pub fn avoid_white_on_white(&mut self) {
        for font in
            std::iter::once(&mut self.style.font).chain(self.runs.iter_mut().map(|r| &mut r.font))
        {
            if font.color.is_some_and(near_white) {
                font.color = None;
            }
        }
    }
    pub fn shift(&mut self, n: u32) {
        for run in &mut self.runs {
            run.start += n
        }
    }
    pub fn left(&self) -> f64 {
        5. + self
            .style
            .left
            .unwrap_or(0.)
            .clamp(0., (self.width - 32.).max(0.))
    }
    pub fn top(&self) -> f64 {
        self.style.before.unwrap_or(5.).clamp(0., 360.)
    }
}
pub(crate) fn near_white(c: u32) -> bool {
    (c >> 16) >= 235 && (c >> 8 & 255) >= 235 && (c & 255) >= 235
}
// Position in the document in DIPs. A paragraph keeps its original text even
// when several parts of the same DirectWrite layout appear on different pages.
#[derive(Default, Clone, Copy)]
pub(crate) struct Piece {
    pub row: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dx: f64,
    pub dy: f64,
    pub layout: usize,
    pub base: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Anchor {
    pub square: bool,
    pub align: Option<Align>,
    pub offset: Option<f64>,
    pub from_page: bool,
    pub above: f64,
    pub below: f64,
    pub left: f64,
    pub right: f64,
    pub text_side: Option<Align>,
}

#[derive(Clone, Copy)]
pub(crate) struct Page {
    pub columns: usize,
    pub column_gap: f64,
    pub vertical: bool,
    pub continuous: bool,
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}
impl Default for Page {
    fn default() -> Self {
        Self {
            columns: 1,
            column_gap: 36.,
            vertical: false,
            continuous: false,
            width: WIDTH + 2. * PAD,
            height: 0.,
            left: PAD,
            right: PAD,
            top: 0.,
            bottom: 0.,
        }
    }
}
pub(crate) const GAP: f64 = 16.;
pub(crate) struct Row {
    pub kind: Kind,
    pub cells: Vec<String>,
    pub formats: Vec<Format>,
    pub layouts: Vec<Option<IDWriteTextLayout>>,
    pub height: f64,
    pub top: f64,
    pub width: f64,
}
impl Row {
    fn columns(&mut self, body: f64) {
        self.width = body.max(64. * self.cells.len() as f64);
        let sum: f64 = self.formats.iter().map(|f| f.width).sum();
        let count = self.cells.len() as f64;
        let weighted = sum > 0. && self.formats.iter().all(|f| f.width > 0.);
        let mut x = 0.;
        for f in &mut self.formats {
            f.x = x;
            f.width = if weighted {
                (self.width * f.width / sum).max(32.)
            } else {
                self.width / count
            };
            x += f.width;
        }
        self.width = x;
    }
}
#[derive(Default)]
pub(crate) struct Word {
    pub page: Page,
    pub sections: Vec<(usize, Page)>,
    width: f64,
    pub pieces: Vec<Piece>,
    // Sorted by screen Y, with prefix maximum bottom for visibility queries.
    order: Vec<(usize, f64)>,
    pub breaks: Vec<f64>,
    height: f64,
    run_count: usize,
    pub rows: Vec<Row>,
    pub pictures: Pictures,
    pub selection: Option<(usize, usize)>,
    pub omitted: bool,
    bytes: usize,
    cells: usize,
}
#[derive(Default)]
pub(crate) struct Pictures {
    items: Vec<Picture>,
    pub image_bytes: usize,
    pub expected: usize,
    attempts: usize,
}
impl std::ops::Deref for Pictures {
    type Target = [Picture];
    fn deref(&self) -> &Self::Target {
        &self.items
    }
}
impl Pictures {
    fn budget(&self) -> usize {
        // Share the 128 MiB limit across known media parts. Also leave
        // space for thumbnails when a legacy file has no image inventory.
        let expected = self.expected.clamp(self.attempts, 256);
        let reserve = (256 - expected) * 128 * 128 * 4;
        let available = 128 * MIB as usize - self.image_bytes;
        available.saturating_sub(reserve) / (expected + 1 - self.attempts)
    }
    pub fn add(&mut self, data: &[u8]) -> Option<usize> {
        self.attempts += 1;
        if self.attempts > 256 || data.len() > 16 * MIB as usize {
            return None;
        }
        let budget = self.budget();
        if budget < 4 {
            return None;
        }
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        }
        let result = Picture::decode(data, budget);
        unsafe {
            CoUninitialize();
        }
        let p = result.ok()??;
        self.image_bytes += p.pixels.len();
        self.items.push(p);
        Some(self.items.len() - 1)
    }
}
impl Word {
    pub fn push(&mut self, kind: Kind, cells: Vec<String>) -> Result<(), String> {
        self.formatted(kind, cells, Vec::new())
    }
    pub fn formatted(
        &mut self,
        kind: Kind,
        cells: Vec<String>,
        mut formats: Vec<Format>,
    ) -> Result<(), String> {
        if cells.is_empty() {
            return Ok(());
        }
        formats.resize_with(cells.len(), Format::default);
        for format in &mut formats {
            format.fill = format.fill.or(format.style.shading);
            // Omitted shapes or table styles can leave white text on paper.
            if format.fill.is_none_or(near_white) {
                format.avoid_white_on_white();
            }
        }
        self.run_count += formats.iter().map(|f| f.runs.len()).sum::<usize>();
        if self.run_count > 100000 {
            return Err(LARGE.into());
        }
        self.cells += cells.len();
        self.bytes += cells.iter().map(String::len).sum::<usize>();
        if self.cells > MAX_CELLS
            || self.bytes > MAX_TEXT
            || cells.len() > 128
            || cells.iter().any(|s| s.len() > 65536)
        {
            return Err(LARGE.into());
        }
        if kind == Kind::Notice {
            self.omitted = true
        }
        self.rows.push(Row {
            kind,
            cells,
            formats,
            top: 0.,
            width: 0.,
            layouts: Vec::new(),
            height: 0.,
        });
        Ok(())
    }
    pub fn line(&mut self, kind: Kind, text: String) -> Result<(), String> {
        self.push(kind, vec![text])
    }
    // Measure once on the loader thread. Zoom scales the same DirectWrite layouts.
    pub fn prepare(&mut self) -> Result<(), String> {
        if self.rows.is_empty() {
            self.line(Kind::Notice, "表示できる本文がありません".into())?
        }
        flow::layout(self)
    }
    pub fn rescale(&self, v: &mut View) {
        let z = v.zoom;
        v.x.extent = self.width * z;
        v.y.edges.clear();
        v.y.edges
            .extend(self.order.iter().map(|&(i, _)| self.pieces[i].y * z));
        v.y.edges.push(self.height * z);
    }
    pub fn resize(&self, v: &mut View) {
        v.x.page = v.width.max(1.);
        v.y.page = (v.height - FOOT).max(1.);
    }
    pub fn origin(&self, v: &View) -> f64 {
        ((v.width / v.zoom - self.width) / 2.).max(0.) - v.x.offset / v.zoom
    }
    pub fn visible(&self, v: &View) -> impl DoubleEndedIterator<Item = &Piece> {
        self.between(v.y.offset / v.zoom, (v.y.offset + v.y.page) / v.zoom)
    }
    fn between(&self, top: f64, bottom: f64) -> impl DoubleEndedIterator<Item = &Piece> {
        let start = self.order.partition_point(|&(_, bottom)| bottom <= top);
        let end = self
            .order
            .partition_point(|&(i, _)| self.pieces[i].y < bottom);
        self.order[start..end.max(start)]
            .iter()
            .map(|&(i, _)| &self.pieces[i])
            .filter(move |p| p.y + p.height > top)
    }
    pub fn mouse(&mut self, v: &mut View, x: f64, y: f64, down: bool) {
        if down && (y >= v.height - FOOT || x < 0.) {
            return;
        }
        let px = x / v.zoom - self.origin(v);
        let py = (y + v.y.offset) / v.zoom;
        // Drag to the closest fragment across the gutter or the gap between pages.
        let hit = self
            .between(
                (v.y.offset + y.min(0.)) / v.zoom,
                (v.y.offset + v.y.page.max(y + 1.)) / v.zoom,
            )
            .filter_map(|p| {
                let dx = (px - p.x).clamp(0., p.width) - (px - p.x);
                let dy = (py - p.y).clamp(0., p.height) - (py - p.y);
                let distance = dx * dx + dy * dy;
                (!down || distance == 0.).then_some((distance, p.row))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = hit {
            if down {
                v.drag = true;
                v.message.clear();
                self.selection = Some((i, i))
            } else if let Some((_, end)) = &mut self.selection {
                *end = i;
            }
        }
        if !down && (y < 0. || y > v.y.page) {
            v.y.offset += if y < 0. { -32. } else { 32. }
        }
    }
    pub fn key(&mut self, v: &mut View, k: VIRTUAL_KEY, ctrl: bool) {
        match k {
            VK_A if ctrl && !self.rows.is_empty() => {
                self.selection = Some((0, self.rows.len() - 1));
                v.message.clear()
            }
            VK_ESCAPE => {
                self.selection = None;
                v.message.clear()
            }
            VK_HOME if ctrl => self.selection = None,
            _ => {}
        }
    }
    pub fn find(&mut self, v: &mut View, query: &str, back: bool) {
        if query.is_empty() {
            return;
        }
        let q = query.to_lowercase();
        let n = self.rows.len();
        let start = self
            .selection
            .map_or(if back { 0 } else { n.saturating_sub(1) }, |(_, i)| i);
        for step in 1..=n {
            let i = if back {
                (start + n - step) % n
            } else {
                (start + step) % n
            };
            let row = &self.rows[i];
            if let Some((c, pos)) = row.cells.iter().enumerate().find_map(|(c, cell)| {
                let lower = cell.to_lowercase();
                let start = lower.find(&q)?;
                Some((c, lower[..start].encode_utf16().count() as u32))
            }) {
                self.selection = Some((i, i));
                let table = row.kind == Kind::Table;
                let index = self.pieces.partition_point(|p| {
                    p.row < i || (p.row == i && !table && p.end != 0 && p.end <= pos)
                });
                let Some(p) = self.pieces.get(index).filter(|p| p.row == i) else {
                    return;
                };
                let f = &row.formats[c];
                let (mut x, mut y) = (0., 0.);
                let mut hit = DWRITE_HIT_TEST_METRICS::default();
                if let Some(Some(layout)) = row.layouts.get(if table { c } else { p.layout }) {
                    unsafe {
                        let _ = layout.HitTestTextPosition(
                            pos.saturating_sub(p.base),
                            false,
                            &mut x,
                            &mut y,
                            &mut hit,
                        );
                    }
                }
                let (dx, dy) = if table {
                    (f.x + f.left(), f.top())
                } else {
                    (p.dx, p.dy)
                };
                let hit_x = (p.x + dx + x as f64) * v.zoom;
                let hit_y = (p.y + dy + y as f64) * v.zoom;
                v.x.offset = (hit_x - v.x.page / 2.).clamp(0., (v.x.total() - v.x.page).max(0.));
                let top = p.y * v.zoom;
                if top < v.y.offset || top >= v.y.offset + v.y.page {
                    v.y.offset = top;
                } else if (p.y + p.height) * v.zoom > v.y.offset + v.y.page {
                    v.y.offset = top.min((p.y + p.height) * v.zoom - v.y.page);
                }
                if hit_y < v.y.offset || hit_y + hit.height as f64 * v.zoom > v.y.offset + v.y.page
                {
                    v.y.offset = (hit_y - v.y.page / 3.).max(0.);
                }
                v.message.clear();
                return;
            }
        }
        v.message = "見つかりませんでした".into()
    }
    pub fn copy(&self) -> Result<Vec<u16>, String> {
        let (a, b) = self.selection.ok_or("コピーする段落を選択してください")?;
        let mut text = String::new();
        for (index, row) in self.rows[a.min(b)..=a.max(b)].iter().enumerate() {
            if index > 0 {
                text.push_str("\r\n")
            }
            text.push_str(&row.cells.join("\t").replace('\n', "\r\n"));
        }
        Ok(text.encode_utf16().collect())
    }
}

#[test]
fn image_budget_preserves_room_for_every_supported_picture() {
    for count in [0, 3, 20, 48, 256] {
        let mut images = Pictures {
            expected: count,
            ..Default::default()
        };
        for i in 1..=256 {
            images.attempts = i;
            let bytes = images.budget().min(1600 * 1200 * 4);
            if i <= count && count <= 20 {
                assert!(bytes >= 1280 * 960 * 4);
            }
            assert!(bytes >= 128 * 128 * 4);
            images.image_bytes += bytes;
        }
        assert!(images.image_bytes <= 128 * MIB as usize);
    }
}

// Read a plain text base from common Word overstrikes (enclosures and ruby).
// Do not evaluate the field code, resolve references or emit raw instructions.
pub(crate) fn equation_base<'a>(code: &'a str, omitted: &mut bool) -> Option<&'a str> {
    let code = code.trim();
    if !code.get(..2)?.eq_ignore_ascii_case("eq")
        || code[2..].starts_with(|c: char| c != '\\' && !c.is_whitespace())
    {
        return None;
    }
    let base = (|| {
        let (switches, rest) = code[2..].split_once('(')?;
        if !switches
            .split('\\')
            .any(|s| s.trim().eq_ignore_ascii_case("o"))
        {
            return None;
        }
        let (args, _) = rest.rsplit_once(')')?;
        let (_, text) = args.rsplit_once([',', ';'])?;
        let text = text.trim();
        (!text.is_empty() && !text.contains(['\\', '(', ')']) && !text.contains(char::is_control))
            .then_some(text)
    })();
    *omitted |= base.is_none();
    base
}
