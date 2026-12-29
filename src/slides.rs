use crate::{
    LARGE, View,
    word::{self, Align, Format, Kind, MAX_TEXT, Pictures, Typesetter},
};
use windows::Win32::{Graphics::DirectWrite::IDWriteTextLayout, UI::Input::KeyboardAndMouse::*};
pub(crate) mod animation;
pub(crate) mod geometry;

pub(crate) const GAP: f64 = 18.;
pub(crate) const MAX_PAGES: usize = 2000;
const MAX_SHAPES: usize = 25000;
pub(crate) const BAD: &str = "スライドの情報が見つからないか、壊れています";
pub(crate) type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Default)]
pub(crate) struct Bounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Bounds {
    pub fn valid(self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.abs() <= 1_000_000.)
            && self.w >= 0.
            && self.h >= 0.
    }
    // Map a group's child coordinate system to its rectangle on the slide.
    pub fn map(self, from: Bounds, to: Bounds) -> Self {
        // A line-only group can have no extent on one axis. Its offset still applies.
        let sx = if from.w > 0. { to.w / from.w } else { 1. };
        let sy = if from.h > 0. { to.h / from.h } else { 1. };
        Self {
            x: to.x + (self.x - from.x) * sx,
            y: to.y + (self.y - from.y) * sy,
            w: self.w * sx,
            h: self.h * sy,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaceholderKind {
    Title,
    Subtitle,
    Body,
    Object,
    Number,
    Footer,
    Header,
    Date,
}
#[derive(Clone, Copy)]
pub(crate) struct Placeholder {
    pub index: Option<u32>,
    pub kind: PlaceholderKind,
}
#[derive(Clone, Copy)]
pub(crate) enum TextAnchor {
    Top,
    Center,
    Bottom,
}
#[derive(Default)]
pub(crate) struct Shape {
    pub object: u32,
    pub path: Box<[windows_numerics::Vector2]>,
    pub markers: Box<[geometry::Marker]>,
    pub cubic: bool,
    pub weight: f32,
    pub dash: u8,
    pub rect: Bounds,
    pub transform: geometry::Transform,
    pub fmt: Format,
    // Applies to the solid fill only. Text, border and image have their own paint.
    pub fill_transparency: f32,
    pub stroke: Option<u32>,
    pub ellipse: bool,
    pub line: bool,
    pub image: Option<usize>,
    pub text: String,
    pub number_fields: Box<[(usize, u32)]>,
    pub title: bool,
    pub table: bool,
    // Brightness contributed by objects, and remaining transmission to the slide.
    pub backdrop: Option<(f32, f32)>,
    pub bullets: Option<bool>,
    pub anchor: Option<TextAnchor>,
    pub placeholder: Option<Placeholder>,
    pub layout: Option<IDWriteTextLayout>,
    pub inset: f64,
    pub dy: f64,
}
impl Shape {
    fn unrotate(&self, x: f64, y: f64) -> (f64, f64) {
        geometry::Transform {
            degrees: -self.transform.degrees,
            ..Default::default()
        }
        .point(self.rect, x, y)
    }
    pub fn visual_bounds(&self) -> Bounds {
        let r = self.rect;
        if self.transform.degrees == 0. {
            return r;
        }
        let (sin, cos) = self.transform.degrees.to_radians().sin_cos();
        let w = r.w * cos.abs() + r.h * sin.abs();
        let h = r.w * sin.abs() + r.h * cos.abs();
        Bounds {
            x: r.x + (r.w - w) * 0.5,
            y: r.y + (r.h - h) * 0.5,
            w,
            h,
        }
    }
    pub fn notice(&mut self, text: &str) {
        self.text = text.into();
        self.fmt = Format::default();
        self.fill_transparency = 0.;
        self.fmt.fill = Some(0xfff4da);
        self.fmt.style.align = Some(Align::Center);
        self.fmt.style.font.color = Some(0x805318);
        self.fmt.style.font.size = Some(16.);
        self.anchor = Some(TextAnchor::Center);
    }
    // Resolve only the label. Geometry, images, layers and backdrop stay shared.
    fn numbered_text(&self, number: &str) -> Res<Self> {
        let extra = number.len() - 1;
        let size = self.text.len() + extra * self.number_fields.len();
        if size > 65536 {
            return Err(LARGE.into());
        }
        let mut text = String::with_capacity(size);
        let mut start = 0;
        for &(pos, _) in &self.number_fields {
            text.push_str(self.text.get(start..pos).ok_or(BAD)?);
            text.push_str(number);
            start = pos + 1;
        }
        text.push_str(self.text.get(start..).ok_or(BAD)?);
        let mut runs = self.fmt.runs.clone();
        let shifted = |p: u32| {
            p + (extra
                * self
                    .number_fields
                    .partition_point(|&(_, offset)| offset < p)) as u32
        };
        for r in &mut runs {
            let end = shifted(r.start + r.len);
            r.start = shifted(r.start);
            r.len = end - r.start;
        }
        Ok(Self {
            rect: self.rect,
            anchor: self.anchor,
            inset: self.inset,
            text,
            fmt: Format {
                style: self.fmt.style.clone(),
                runs,
                ..Default::default()
            },
            ..Default::default()
        })
    }
    fn prepare(&mut self, typesetter: &Typesetter) -> windows::core::Result<bool> {
        if self.text.is_empty() {
            return Ok(true);
        }
        let r = self.rect;
        let f = &mut self.fmt;
        self.inset = self.inset.max(8f64.min(r.w / 12.));
        let width = (r.w - 2. * self.inset).max(1.);
        let units: Vec<_> = self.text.encode_utf16().collect();
        f.style
            .font
            .size
            .get_or_insert(if self.title { 38. } else { 24. });
        if self.title {
            f.style.font.bold.get_or_insert(true);
        }
        let mut result = typesetter.measure(Kind::Paragraph, f, &units, 0, width, false)?;
        // One bounded retry for text whose font metrics differ from PowerPoint.
        if result.1 > r.h + 1. {
            let ratio = (r.h / result.1).clamp(0.1, 1.) as f32;
            let scale = if result.2 == 1 || self.text.contains('\n') {
                ratio
            } else {
                ratio.sqrt()
            };
            for font in
                std::iter::once(&mut f.style.font).chain(f.runs.iter_mut().map(|r| &mut r.font))
            {
                if let Some(size) = &mut font.size {
                    *size = (*size * scale).max(8f32.min(*size));
                }
            }
            result = typesetter.measure(Kind::Paragraph, f, &units, 0, width, false)?;
        }
        let (layout, h, _) = result;
        unsafe {
            layout.SetMaxHeight((h + 1.) as f32)?;
        }
        let space = (r.h - h).max(0.);
        let margin = (space * 0.5).min(5.);
        self.dy = match self.anchor.unwrap_or(TextAnchor::Top) {
            TextAnchor::Top => margin,
            TextAnchor::Center => space * 0.5,
            TextAnchor::Bottom => space - margin,
        };
        self.layout = Some(layout);
        Ok(h <= r.h + 1.)
    }
}

#[derive(Default)]
pub(crate) struct Slide {
    pub effects: Vec<animation::Effect>,
    pub items: Vec<Shape>,
    pub bg: Option<u32>,
    pub bg_image: Option<usize>,
    pub bg_crop: [f32; 4],
    pub bg_transparency: f32,
    pub hide_master: bool,
    pub omitted: bool,
    pub parent: Option<usize>,
    pub text_styles: Option<Box<[(word::ParagraphStyle, bool); 2]>>,
    pub numbered: Vec<Shape>,
}
impl Slide {
    // Master graphics can be hidden without losing the layout, background
    // or placeholder definitions required for inheritance.
    fn template_indices(&self, templates: &[Slide]) -> [Option<usize>; 2] {
        let layout = self.parent.filter(|_| !self.hide_master);
        let master = layout
            .map(|i| &templates[i])
            .filter(|s| !s.hide_master)
            .and_then(|s| s.parent);
        [master, layout]
    }
    pub fn visible_templates<'a>(&self, templates: &'a [Slide]) -> [Option<&'a Slide>; 2] {
        self.template_indices(templates)
            .map(|i| i.map(|j| &templates[j]))
    }
    // Composite at the text box centre once, in reverse paint order. An
    // opaque card hides everything behind it, including a background photo.
    fn backdrop(&self, index: usize, templates: &[Slide], template: bool) -> Option<(f32, f32)> {
        use crate::render::brightness;
        let r = self.items[index].rect;
        let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        let (mut light, mut through) = (0., 1.);
        let [master, layout] = self.visible_templates(templates);
        for layer in [Some(self), layout, master].into_iter().flatten() {
            let local = std::ptr::eq(layer, self);
            let items = if local {
                &layer.items[..=index]
            } else {
                &layer.items[..]
            };
            // Keep dense presentations bounded even for transparent labels.
            for b in items.iter().rev().take(128) {
                if b.line
                    || ((!local || template) && b.placeholder.is_some())
                    || (b.fmt.fill.is_none() && b.image.is_none())
                {
                    continue;
                }
                let (x, y) = b.unrotate(cx, cy);
                let q = b.rect;
                if x < q.x || x > q.x + q.w || y < q.y || y > q.y + q.h {
                    continue;
                }
                if b.ellipse
                    && ((x - q.x) / q.w - 0.5).powi(2) + ((y - q.y) / q.h - 0.5).powi(2) > 0.25
                {
                    continue;
                }
                if b.image.is_some() && through * (1. - b.fmt.image_transparency) > 0.1501 {
                    return None;
                }
                if let Some(fill) = b.fmt.fill {
                    light += brightness(fill) * through * (1. - b.fill_transparency);
                    through *= b.fill_transparency;
                    if through == 0. {
                        return Some((light, through));
                    }
                }
            }
            if items.len() > 128 {
                return None;
            }
        }
        Some((light, through))
    }
    fn prepare(&mut self, ts: &Typesetter, templates: &[Slide], template: bool) {
        for i in 0..self.items.len() {
            if self.items[i].text.is_empty() {
                continue;
            }
            let backdrop = self.backdrop(i, templates, template);
            let item = &mut self.items[i];
            item.backdrop = backdrop;
            if item.number_fields.is_empty() && !item.prepare(ts).unwrap_or(false) {
                self.omitted = true;
            }
        }
        for label in &mut self.numbered {
            if !label.prepare(ts).unwrap_or(false) {
                self.omitted = true;
            }
        }
    }
}
type Position = (usize, usize);
#[derive(Default)]
pub(crate) struct Deck {
    pub playback: Option<animation::Playback>,
    pub w: f64,
    pub h: f64,
    pub pages: Vec<Slide>,
    pub templates: Vec<Slide>,
    pub pictures: Pictures,
    pub selection: Option<(Position, Position)>,
    count: usize,
    bytes: usize,
    runs: usize,
}
impl Deck {
    pub fn new(w: f64, h: f64) -> Res<Self> {
        if !(48.0..=8192.).contains(&w) || !(48.0..=8192.).contains(&h) {
            return Err(BAD.into());
        }
        Ok(Self {
            w,
            h,
            ..Default::default()
        })
    }
    // Only text with a slide-number field needs a separate layout for each
    // visible page. Keep these labels in the renderer's master/layout order.
    pub fn resolve_numbers(&mut self, first: i64) -> Res<()> {
        let fields: Vec<Vec<_>> = self
            .templates
            .iter()
            .map(|t| {
                t.items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| (!s.number_fields.is_empty()).then_some(i))
                    .collect()
            })
            .collect();
        if fields.iter().all(Vec::is_empty) {
            return Ok(());
        }
        for p in 0..self.pages.len() {
            let number = (first + p as i64).to_string();
            for layer in self.pages[p]
                .template_indices(&self.templates)
                .into_iter()
                .flatten()
            {
                for &idx in &fields[layer] {
                    let label = self.templates[layer].items[idx].numbered_text(&number)?;
                    self.account(&label)?;
                    self.pages[p].numbered.push(label);
                }
            }
        }
        Ok(())
    }
    fn account(&mut self, item: &Shape) -> Res<()> {
        self.count += 1;
        self.bytes += item.text.len();
        self.runs += item.fmt.runs.len();
        if self.count > MAX_SHAPES
            || self.bytes > MAX_TEXT
            || item.text.len() > 65536
            || self.runs > 100000
        {
            return Err(LARGE.into());
        }
        Ok(())
    }
    pub fn push(&mut self, page: &mut Slide, mut item: Shape) -> Res<()> {
        self.account(&item)?;
        if !item.rect.valid() {
            return Err(BAD.into());
        }
        if !item.line && (item.rect.w < 1. || item.rect.h < 1.) {
            if item.text.is_empty() && item.image.is_none() {
                // Keep subpixel bars in dense charts, especially when zooming.
                if item.rect.w > 0. && item.rect.h > 0. && item.fmt.fill.is_some() {
                    page.items.push(item);
                }
                return Ok(());
            }
            let n = page.items.len().min(9) as f64;
            item.rect = Bounds {
                x: self.w * 0.05,
                y: self.h * (0.04 + n * 0.09),
                w: self.w * 0.9,
                h: self.h * 0.09,
            };
            page.omitted = true;
        }
        page.items.push(item);
        Ok(())
    }
    pub fn fits(&self, items: &[Shape]) -> bool {
        self.count + items.len() <= MAX_SHAPES
            && self.bytes + items.iter().map(|s| s.text.len()).sum::<usize>() <= MAX_TEXT
    }
    pub fn prepare(&mut self) -> Res<()> {
        if self.pages.is_empty() {
            return Err(BAD.into());
        }
        let ts = Typesetter::new().map_err(|_| BAD)?;
        // A layout is appended after its master.
        for i in 0..self.templates.len() {
            let (parents, rest) = self.templates.split_at_mut(i);
            rest[0].prepare(&ts, parents, true);
        }
        for page in &mut self.pages {
            page.prepare(&ts, &self.templates, false);
        }
        Ok(())
    }
    pub fn scale(&self, v: &View) -> f64 {
        ((v.width - 2. * GAP) / self.w).clamp(0.05, 1.) * v.zoom
    }
    pub fn left(&self, v: &View) -> f64 {
        ((v.width - self.w * self.scale(v)) / 2.).max(GAP) - v.x.offset
    }
    pub fn resize(&self, v: &mut View) {
        v.x.page = v.width.max(1.);
        v.y.page = (v.height - word::FOOT).max(1.);
        let w = self.w * self.scale(v) + 2. * GAP;
        if v.x.extent != w {
            let (old_w, old_h) = (v.x.total(), v.y.total());
            self.rescale(v);
            if old_w > 0. && old_h > 0. {
                v.x.offset *= w / old_w;
                v.y.offset *= v.y.total() / old_h;
            }
        }
    }
    pub fn rescale(&self, v: &mut View) {
        let z = self.scale(v);
        v.x.extent = self.w * z + 2. * GAP;
        v.y.init(self.pages.len(), |_| self.h * z + GAP);
        v.y.extent = v.y.edges.last().copied().unwrap_or_default() + GAP;
    }
    pub fn mouse(&mut self, v: &mut View, x: f64, y: f64, down: bool) {
        if down {
            self.playback = None;
        }
        if down && y >= v.y.page {
            return;
        }
        let Some(p) = v.y.hit(y) else { return };
        let z = self.scale(v);
        let x = (x - self.left(v)) / z;
        let y = (y + v.y.offset - v.y.edges[p] - GAP) / z;
        let hit = self.pages[p]
            .items
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, i)| !i.text.is_empty())
            .filter_map(|(n, i)| {
                let r = i.rect;
                let (x, y) = i.unrotate(x, y);
                let dx = x - x.clamp(r.x, r.x + r.w);
                let dy = y - y.clamp(r.y, r.y + r.h);
                let d = dx * dx + dy * dy;
                (!down || d == 0.).then_some((d, n))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if down {
            self.selection = hit.map(|(_, n)| ((p, n), (p, n)));
            v.message.clear();
            v.drag = self.selection.is_some();
        } else if let (Some((_, b)), Some((_, n))) = (&mut self.selection, hit) {
            *b = (p, n);
        }
    }
    pub fn key(&mut self, v: &mut View, k: VIRTUAL_KEY, ctrl: bool) {
        if k == VK_ESCAPE || k == VK_A && ctrl {
            self.playback = None;
        }
        match k {
            VK_A if ctrl => self.selection = Some(((0, 0), (self.pages.len() - 1, usize::MAX))),
            VK_ESCAPE | VK_HOME => self.selection = None,
            _ => return,
        }
        v.message.clear();
    }
    fn texts(&self) -> impl DoubleEndedIterator<Item = (Position, &Shape)> {
        self.pages.iter().enumerate().flat_map(|(p, page)| {
            page.items
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.text.is_empty())
                .map(move |(i, s)| ((p, i), s))
        })
    }
    pub fn copy(&self) -> Res<Vec<u16>> {
        let (a, b) = self.selection.ok_or("コピーする文字を選択してください")?;
        let mut text = String::new();
        for (_, item) in self
            .texts()
            .filter(|(pos, _)| (a.min(b)..=a.max(b)).contains(pos))
        {
            if !text.is_empty() {
                text.push_str("\r\n")
            }
            text.push_str(&item.text.replace('\n', "\r\n"));
        }
        if text.is_empty() {
            return Err("選択範囲に文字がありません".into());
        }
        Ok(text.encode_utf16().collect())
    }
    pub fn find(&mut self, v: &mut View, q: &str, back: bool) {
        self.playback = None;
        if q.is_empty() {
            return;
        }
        let q = q.to_lowercase();
        let entries = self
            .texts()
            .filter(|(_, i)| i.text.to_lowercase().contains(&q));
        let mut first = None;
        let start = self.selection.map(|(_, b)| b);
        let mut found = None;
        for (pos, s) in entries {
            let r = s.visual_bounds();
            first.get_or_insert((pos, r));
            if back {
                if start.is_none_or(|a| pos < a) {
                    found = Some((pos, r));
                }
                first = Some((pos, r));
            } else if start.is_none_or(|a| pos > a) {
                found = Some((pos, r));
                break;
            }
        }
        if let Some((pos, r)) = found.or(first) {
            self.selection = Some((pos, pos));
            let z = self.scale(v);
            let y = v.y.edges[pos.0] + GAP;
            v.y.offset = (y + (r.y + r.h) * z - v.y.page)
                .min(y + r.y * z)
                .max(y - GAP);
            v.x.offset = ((r.x + r.w / 2.) * z + GAP - v.x.page / 2.)
                .clamp(0., (v.x.total() - v.x.page).max(0.));
            v.message.clear()
        } else {
            v.message = "見つかりませんでした".into()
        }
    }
}
