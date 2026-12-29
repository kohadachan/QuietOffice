// PresentationML. Only relationships inside the package are followed.
use crate::{
    LARGE,
    package::{Attr, Node::*, Package, percentage, walk},
    slides::geometry::{Geometry, Group, Preset},
    slides::{
        BAD, Bounds, Deck, MAX_PAGES, Placeholder, PlaceholderKind, Res, Shape, Slide, TextAnchor,
    },
    word::{Align, Font, Run},
    xlsx::rgb,
};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek},
};

mod chart;
mod diagram;
mod shapes;
mod timing;

use windows_numerics::Vector2;

type Links = HashMap<String, (String, String)>;
#[derive(Clone, Default)]
struct Palette {
    colors: HashMap<String, u32>,
    mapping: HashMap<&'static str, u32>,
    line_widths: Vec<f32>,
}
fn related<'a>(links: &'a Links, kind: &str) -> Option<&'a str> {
    links
        .values()
        .find(|(k, _)| k == kind)
        .map(|(_, path)| path.as_str())
}
fn emu(s: &str) -> f64 {
    s.parse::<i64>().unwrap_or(0) as f64 / 9525.
}
fn fill_alpha(transparency: &mut f32, op: &str, value: &str) {
    let Some(v) = percentage(value) else {
        return;
    };
    let current = 1. - *transparency;
    let opacity = match op {
        "alphaMod" => current * v,
        "alphaOff" => current + v,
        _ => v,
    };
    *transparency = 1. - opacity.clamp(0., 1.);
}
// Change HSL lightness without losing the hue or saturation of the theme color.
fn adjust(rgb: u32, op: &str, value: f32) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 255) as f32 / 255.);
    let l = (r.max(g).max(b) + r.min(g).min(b)) * 0.5;
    let new_l = match op {
        "lumMod" => l * value,
        "lumOff" => l + value,
        "lum" => value,
        _ => l,
    }
    .clamp(0., 1.);
    let ratio = new_l.min(1. - new_l) / l.min(1. - l).max(f32::EPSILON);
    let channel = |c: f32| {
        let x = match op {
            "tint" => 1. - (1. - c) * value,
            "shade" => c * value,
            _ => new_l + (c - l) * ratio,
        };
        (x.clamp(0., 1.) * 255.).round() as u32
    };
    channel(r) << 16 | channel(g) << 8 | channel(b)
}
fn palette(xml: &str, root: &str) -> Res<Palette> {
    let mut theme = Palette::default();
    walk(xml, root, |n, path, event| {
        if let Open(a) = event
            && matches!(n, "srgbClr" | "sysClr" | "prstClr")
            && path.iter().rev().nth(1).is_some_and(|p| p == "clrScheme")
            && !path.iter().any(|p| p == "extraClrSchemeLst")
            && let Some(c) = color(&theme, n, a)
        {
            if theme.colors.len() > 128 {
                return Err(LARGE.into());
            }
            theme.colors.insert(path.last().unwrap().clone(), c);
        } else if let Open(a) = event
            && n == "ln"
            && path.last().is_some_and(|p| p == "lnStyleLst")
            && theme.line_widths.len() < 32
        {
            theme.line_widths.push(shapes::width(a));
        }
        Ok(())
    })?;
    Ok(theme)
}
impl Palette {
    fn base(&self, key: &str) -> Option<u32> {
        let k = match key {
            "tx1" => "dk1",
            "tx2" => "dk2",
            "bg1" => "lt1",
            "bg2" => "lt2",
            _ => key,
        };
        self.colors.get(k).copied().or(match k {
            "lt1" => Some(0xffffff),
            "dk1" => Some(0x141c29),
            "lt2" => Some(0xe7e6e6),
            "dk2" => Some(0x15324c),
            "accent1" => Some(0x4472c4),
            "accent2" => Some(0xed7d31),
            "accent3" => Some(0xa5a5a5),
            "accent4" => Some(0xffc000),
            "accent5" => Some(0x5b9bd5),
            "accent6" => Some(0x70ad47),
            _ => None,
        })
    }
    fn scheme(&self, key: &str) -> Option<u32> {
        self.mapping.get(key).copied().or_else(|| self.base(key))
    }
}

// Resolve the slide's map before interpreting inherited colors. A template
// is shared only between slides that request the same effective mapping.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Mapping {
    master: bool,
    overrides: [Option<u32>; 12],
    slots: [Option<&'static str>; 12],
}
impl Mapping {
    const KEYS: [&'static str; 12] = [
        "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    const BASE: [&'static str; 12] = [
        "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    fn override_colors<R: Read + Seek>(&mut self, pkg: &mut Package<R>, links: &Links) -> Res<()> {
        if let Some(p) = related(links, "themeOverride") {
            let colors = palette(&pkg.part(p)?, "themeOverride")?.colors;
            for (slot, key) in self.overrides.iter_mut().zip(Self::BASE) {
                if slot.is_none() {
                    *slot = colors.get(key).copied();
                }
            }
        }
        Ok(())
    }
    fn inherit(&mut self, xml: &str, root: &str) -> Res<()> {
        if self.master && root == "sldLayout" || !xml.contains("clrMap") {
            return Ok(());
        }
        walk(xml, root, |n, path, e| {
            let Open(a) = e else { return Ok(()) };
            if path.len() == 2 && path[1] == "clrMapOvr" {
                if n == "masterClrMapping" && root == "sld" {
                    self.master = true;
                }
                if n != "overrideClrMapping" {
                    return Ok(());
                }
            } else if !(n == "clrMap" && root == "sldMaster" && path.len() == 1) {
                return Ok(());
            }
            // The closest definition wins; look up all slots in the base
            // palette, so even swapping two theme colors is well defined.
            for (slot, key) in self.slots.iter_mut().zip(Self::KEYS) {
                if slot.is_none() {
                    let value = a.get(key);
                    *slot = ["lt1", "dk1", "lt2", "dk2"]
                        .into_iter()
                        .chain(Self::KEYS)
                        .find(|&name| name == value);
                }
            }
            Ok(())
        })
    }
    fn apply(self, mut theme: Palette) -> Palette {
        for (key, c) in Self::BASE.into_iter().zip(self.overrides) {
            if let Some(c) = c {
                theme.colors.insert(key.into(), c);
            }
        }
        for (key, slot) in Self::KEYS.into_iter().zip(self.slots) {
            if let Some(c) = slot.and_then(|s| theme.base(s)) {
                theme.mapping.insert(key, c);
            }
        }
        theme
    }
}
fn color(theme: &Palette, n: &str, a: &Attr) -> Option<u32> {
    match n {
        "srgbClr" => rgb(a.get("val")),
        "sysClr" => rgb(a.get("lastClr")),
        "schemeClr" => theme.scheme(a.get("val")),
        "prstClr" => Some(match a.get("val") {
            "black" => 0,
            "white" => 0xffffff,
            "red" => 0xff0000,
            "green" => 0x008000,
            "blue" => 0x0000ff,
            "gray" | "grey" => 0x808080,
            "dkGray" | "dkGrey" => 0xa9a9a9,
            "ltGray" | "ltGrey" => 0xd3d3d3,
            "silver" => 0xc0c0c0,
            "yellow" => 0xffff00,
            "orange" => 0xffa500,
            "gold" => 0xffd700,
            "pink" => 0xffc0cb,
            "purple" => 0x800080,
            "violet" => 0xee82ee,
            "magenta" | "fuchsia" => 0xff00ff,
            "aqua" | "cyan" => 0x00ffff,
            "lime" => 0x00ff00,
            "olive" => 0x808000,
            "teal" => 0x008080,
            "navy" => 0x000080,
            "maroon" => 0x800000,
            "brown" => 0xa52a2a,
            "dkBlue" => 0x00008b,
            "dkRed" => 0x8b0000,
            "dkGreen" => 0x006400,
            "ltBlue" => 0xadd8e6,
            "ltYellow" => 0xffffe0,
            "ltGreen" => 0x90ee90,
            _ => return None,
        }),
        _ => None,
    }
}
fn font(f: &mut Font, a: &Attr) {
    if let Ok(sz @ 100..=40000) = a.get("sz").parse::<u32>() {
        f.size = Some(sz as f32 / 75.)
    }
    if !a.get("b").is_empty() {
        f.bold = Some(a.yes("b"))
    }
    if !a.get("i").is_empty() {
        f.italic = Some(a.yes("i"))
    }
    if !a.get("u").is_empty() {
        f.underline = Some(a.get("u") != "none")
    }
}
fn alignment(a: &Attr) -> Option<Align> {
    match a.get("algn") {
        "l" => Some(Align::Left),
        "ctr" => Some(Align::Center),
        "r" => Some(Align::Right),
        "just" | "dist" => Some(Align::Justify),
        _ => None,
    }
}
fn bounds(x: f64, y: f64, w: f64, h: f64) -> Bounds {
    Bounds { x, y, w, h }
}
fn point(x: f64, y: f64) -> Vector2 {
    Vector2 {
        X: x as f32,
        Y: y as f32,
    }
}
fn accent(theme: &Palette, i: usize) -> u32 {
    let keys = [
        "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    ];
    theme.scheme(keys[i % keys.len()]).unwrap_or_default()
}
fn solid(rect: Bounds, c: u32) -> Shape {
    let mut s = Shape {
        rect,
        ..Default::default()
    };
    s.fmt.fill = Some(c);
    s
}
fn label(rect: Bounds, text: String, size: f64) -> Shape {
    let mut s = Shape {
        rect,
        text,
        anchor: Some(TextAnchor::Center),
        ..Default::default()
    };
    s.fmt.style.font.size = Some(size as f32);
    s.fmt.style.font.color = Some(0x293c53);
    s.fmt.style.align = Some(Align::Center);
    s
}
fn path(rect: Bounds, pts: Vec<Vector2>, c: u32, fill: bool) -> Shape {
    let mut s = Shape {
        rect,
        path: pts.into_boxed_slice(),
        ..Default::default()
    };
    if fill {
        s.fmt.fill = Some(c);
    } else {
        s.stroke = Some(c);
    }
    s
}
fn append_label(text: &mut String, chunk: &str) -> Res<()> {
    if text.len() + chunk.len() > 1024 {
        return Err(LARGE.into());
    }
    text.push_str(chunk);
    Ok(())
}
#[derive(Default)]
struct Object {
    item: Shape,
    geometry: Geometry,
    sites: [(u32, u32); 2],
    figures: Vec<Shape>,
    run: Font,
    para: Font,
    units: u32,
    new_line: bool,
    prefix: bool,
    slide_number: bool,
    number_fields: Vec<(usize, u32)>,
    missing: Option<&'static str>,
    table_row: bool,
    table_cell: bool,
    gradient: (f32, usize),
    no_fill: bool,
    inherited_fill: Option<(u32, f32)>,
}
impl Object {
    fn inherit(&mut self, a: &Attr, deck: &Deck, page: &Slide, layout: bool) {
        use PlaceholderKind::*;
        let s = &mut self.item;
        let index = a.get("idx").parse().ok();
        let mut kind = match a.get("type") {
            "title" | "ctrTitle" => Title,
            "subTitle" => Subtitle,
            "body" => Body,
            "dt" => Date,
            "sldNum" => Number,
            "ftr" => Footer,
            "hdr" => Header,
            _ => Object,
        };
        let parent = page.parent.map(|i| &deck.templates[i]);
        let master = if layout {
            parent
        } else {
            parent.and_then(|p| p.parent).map(|i| &deck.templates[i])
        };
        // Slides match the layout by index. Layouts frequently renumber
        // master placeholders, so use the role there, never just "not title".
        let by_index = parent.filter(|_| !layout).and_then(|p| {
            p.items.iter().find(|i| {
                i.placeholder.is_some_and(|ph| {
                    let indexed = index.is_some() && index == ph.index;
                    let compatible = kind == ph.kind
                        || matches!((kind, ph.kind), (Object, Body) | (Body, Object));
                    (indexed && (compatible || a.get("type").is_empty()))
                        || (compatible && index.unwrap_or(0) == 0 && ph.index.unwrap_or(0) == 0)
                })
            })
        });
        let by_kind = |slide: &Slide, role| {
            slide
                .items
                .iter()
                .position(|i| i.placeholder.is_some_and(|p| p.kind == role))
        };
        let base = by_index
            .or_else(|| {
                let p = parent.filter(|_| !layout && index.is_none())?;
                Some(&p.items[by_kind(p, kind)?])
            })
            .or_else(|| {
                let m = master?;
                let role = match kind {
                    Subtitle | Object => Body,
                    _ => kind,
                };
                Some(&m.items[by_kind(m, role)?])
            });
        if let Some(base) = base {
            if a.get("type").is_empty()
                && let Some(ph) = base.placeholder
            {
                kind = ph.kind;
            }
            s.rect = base.rect;
            self.geometry.transform = base.transform;
            s.anchor = base.anchor;
            s.bullets = base.bullets;
            s.fmt.style.inherit(base.fmt.style.clone());
            self.inherited_fill = base.fmt.fill.map(|c| (c, base.fill_transparency));
        }
        s.title = kind == Title;
        // If the placeholder is missing, inherit the master's style for the
        // same role. Existing placeholders already include these defaults.
        if base.is_none()
            && matches!(kind, Title | Body | Object | Subtitle)
            && let Some(styles) = master.and_then(|m| m.text_styles.as_deref())
        {
            let (style, bullets) = &styles[usize::from(s.title)];
            s.fmt.style.inherit(style.clone());
            s.bullets = Some(*bullets);
        }
        s.placeholder = Some(Placeholder { index, kind });
    }
    fn append(&mut self, s: &str) -> Res<()> {
        if self.item.text.len() + s.len() > 65536 {
            return Err(LARGE.into());
        }
        let len = s.encode_utf16().count() as u32;
        let mut f = self.run.clone();
        f.inherit(self.para.clone());
        if f != Font::default() && len > 0 {
            self.item.fmt.runs.push(Run {
                start: self.units,
                len,
                font: f,
            });
        }
        self.units += len;
        self.item.text.push_str(s);
        Ok(())
    }
    fn frame(&self, groups: &[Group]) -> Bounds {
        groups.iter().rev().fold(self.item.rect, |r, g| g.map(r))
    }
    fn finish(
        mut self,
        deck: &mut Deck,
        page: &mut Slide,
        groups: &[Group],
        template: bool,
        theme: &Palette,
    ) -> Res<()> {
        if !self.figures.is_empty() && deck.fits(&self.figures) {
            for mut shape in self.figures {
                shape.object = self.item.object;
                deck.push(page, shape)?;
            }
            return Ok(());
        }
        let s = &mut self.item;
        if let Some(ph) = s.placeholder {
            // Template placeholders themselves are skipped at paint time.
            if !self.no_fill
                && s.fmt.fill.is_none()
                && let Some((color, transparency)) = self.inherited_fill
            {
                s.fmt.fill = Some(color);
                s.fill_transparency = transparency;
            }
            if s.rect.w <= 0. || s.rect.h <= 0. {
                use PlaceholderKind::*;
                s.rect = match ph.kind {
                    Date | Header | Footer | Number => {
                        let x = match ph.kind {
                            Number => 0.71,
                            Footer => 0.37,
                            _ => 0.03,
                        };
                        let y = if ph.kind == Header { 0.01 } else { 0.925 };
                        s.fmt.style.font.size.get_or_insert(16.);
                        bounds(deck.w * x, deck.h * y, deck.w * 0.26, deck.h * 0.065)
                    }
                    Title => bounds(deck.w * 0.06, deck.h * 0.04, deck.w * 0.88, deck.h * 0.16),
                    Subtitle => bounds(deck.w * 0.06, deck.h * 0.53, deck.w * 0.88, deck.h * 0.24),
                    _ => bounds(deck.w * 0.06, deck.h * 0.23, deck.w * 0.88, deck.h * 0.69),
                };
            }
            if template {
                s.text.clear();
                s.fmt.runs.clear();
            }
        }
        self.geometry.place(s, groups)?;
        if let Some(label) = self.missing {
            page.omitted = true;
            if s.text.is_empty() {
                s.notice(label);
            }
        }
        if s.text.is_empty()
            && s.image.is_none()
            && s.stroke.is_none()
            && s.fmt.fill.is_none()
            && !s.line
            && s.placeholder.is_none()
        {
            return Ok(());
        }
        if !s.text.is_empty() {
            if s.placeholder.is_none() {
                s.number_fields = self.number_fields.into_boxed_slice();
            }
            // Only use the fallback on visible text, after clearing template
            // prompts. Master placeholder colors still have to inherit txStyles.
            if s.fmt.style.font.color.is_none() {
                s.fmt.style.font.color =
                    theme.scheme("tx1").filter(|c| crate::word::near_white(*c));
            }
        }
        deck.push(page, self.item)
    }
}
struct Reader<R> {
    pkg: Package<R>,
    first_number: i64,
    images: HashMap<String, Option<usize>>,
    templates: HashMap<(String, bool, Mapping), usize>,
    themes: Vec<Palette>,
}
impl<R: Read + Seek> Reader<R> {
    fn data(&mut self, links: &Links, id: &str, kind: &str) -> Res<String> {
        let (k, part) = links.get(id).ok_or(BAD)?;
        if k != kind {
            return Err(BAD.into());
        }
        self.pkg.part(part)
    }
    fn image(&mut self, deck: &mut Deck, links: &Links, a: &Attr) -> Option<usize> {
        let (k, path) = links.get(a.get("embed"))?;
        if k != "image" {
            return None;
        }
        if let Some(id) = self.images.get(path) {
            return *id;
        }
        if self.images.len() >= 256 {
            return None;
        }
        let id = self
            .pkg
            .image(path)
            .ok()
            .and_then(|d| deck.pictures.add(&d));
        self.images.insert(path.clone(), id);
        id
    }
    // A slide can inherit from a layout, which in turn inherits from a master.
    fn template(
        &mut self,
        deck: &mut Deck,
        path: &str,
        master: bool,
        mut mapping: Mapping,
    ) -> Res<usize> {
        let key = (path.to_string(), master, mapping);
        if let Some(id) = self.templates.get(&key) {
            return Ok(*id);
        }
        if self.templates.len() >= 512 {
            return Err(LARGE.into());
        }
        let root = if master { "sldMaster" } else { "sldLayout" };
        let xml = self.pkg.part(path)?;
        mapping.inherit(&xml, root)?;
        let links = self.pkg.links(path)?;
        mapping.override_colors(&mut self.pkg, &links)?;
        let (parent, theme) = if master {
            let theme = if let Some(p) = related(&links, "theme") {
                palette(&self.pkg.part(p)?, "theme")?
            } else {
                Palette::default()
            };
            (None, mapping.apply(theme))
        } else if let Some(p) = related(&links, "slideMaster") {
            let m = self.template(deck, p, true, mapping)?;
            (Some(m), self.themes[m].clone())
        } else {
            (None, mapping.apply(Palette::default()))
        };
        let page = self.read(deck, &xml, root, &links, parent, &theme)?;
        let index = deck.templates.len();
        deck.templates.push(page);
        self.themes.push(theme);
        self.templates.insert(key, index);
        Ok(index)
    }
    fn read(
        &mut self,
        deck: &mut Deck,
        xml: &str,
        root: &str,
        links: &Links,
        parent: Option<usize>,
        theme: &Palette,
    ) -> Res<Slide> {
        let mut page = Slide {
            parent,
            bg: parent.and_then(|i| deck.templates[i].bg),
            bg_image: parent.and_then(|i| deck.templates[i].bg_image),
            bg_transparency: parent
                .map(|i| deck.templates[i].bg_transparency)
                .unwrap_or_default(),
            bg_crop: parent
                .map(|i| deck.templates[i].bg_crop)
                .unwrap_or_default(),
            omitted: parent.is_some_and(|i| deck.templates[i].omitted),
            ..Default::default()
        };
        let mut obj: Option<Object> = None;
        let mut groups = Vec::<Group>::new();
        let mut pending = Vec::new();
        const EMBEDDED: &str = "埋め込みオブジェクト（未表示）";
        let mut ole_alternate: Option<(usize, usize)> = None;
        let mut skip: Option<usize> = None;
        let mut timing = timing::Timing::default();
        let mut styles = [
            crate::word::ParagraphStyle::default(),
            crate::word::ParagraphStyle::default(),
        ];
        let mut bullets = [false; 2];
        let mut paint = None;
        walk(xml, root, |n, path, event| {
            if let Some(d) = skip {
                // Only use an internal raster preview of the same OLE object.
                // AlternateContent can wrap either the object or its whole frame.
                if n == "blip"
                    && let Open(a) = event
                    && path.iter().any(|s| s == "pic")
                {
                    let branch = path[d - 1].as_str();
                    let fallback =
                        ole_alternate.filter(|&(depth, _)| branch == "Fallback" && d == depth + 1);
                    if let Some(o) = &mut obj {
                        if (branch == "oleObj" || fallback.is_some())
                            && o.item.image.is_none()
                            && let Some(id) = self.image(deck, links, a)
                        {
                            o.item.image = Some(id);
                            o.missing = None;
                        }
                    } else if let Some((_, i)) = fallback
                        && let Some(s) = page.items.get_mut(i)
                        && s.text == EMBEDDED
                        && let Some(id) = self.image(deck, links, a)
                    {
                        s.text.clear();
                        s.fmt = Default::default();
                        s.image = Some(id);
                    }
                }
                if matches!(event, Close) && path.len() == d {
                    skip = None;
                }
                return Ok(());
            }
            let inside = |tag: &str| path.iter().any(|s| s == tag);
            let last = path.last().map_or("", String::as_str);
            // Embedded drawings have a separate local coordinate system and
            // object ids. Keep the frame's own bounds and any raster preview.
            if obj.is_some() && inside("graphicData") && matches!(event, Open(_)) {
                match n {
                    "lockedCanvas" | "sp" | "pic" | "cxnSp" | "graphicFrame" | "grpSp" => {
                        page.omitted = true;
                        skip = Some(path.len() + 1);
                        return Ok(());
                    }
                    "xfrm" | "prstGeom" | "cNvPr" | "ph" => {
                        skip = Some(path.len() + 1);
                        return Ok(());
                    }
                    _ => {}
                }
            }
            // Commit a color on close, after applying its modifiers in file order.
            match (n, &event) {
                ("srgbClr" | "schemeClr" | "sysClr" | "prstClr", Open(a)) => {
                    paint = color(theme, n, a);
                }
                ("lum" | "lumMod" | "lumOff" | "shade" | "tint", Open(a))
                    if matches!(last, "srgbClr" | "schemeClr" | "sysClr" | "prstClr") =>
                {
                    if let (Some(c), Some(v)) = (paint, percentage(a.get("val"))) {
                        paint = Some(adjust(c, n, v));
                    }
                }
                ("srgbClr" | "schemeClr" | "sysClr" | "prstClr", Close) => {
                    let Some(c) = paint.take() else { return Ok(()) };
                    if inside("effectLst") || inside("effectDag") || inside("sp3d") {
                        return Ok(());
                    }
                    let mut parents = path.iter().rev().skip(1).map(String::as_str);
                    let parent = parents.next();
                    let owner = parents.next();
                    if inside("txStyles") {
                        if parent == Some("solidFill")
                            && owner == Some("defRPr")
                            && inside("lvl1pPr")
                            && (inside("titleStyle") || inside("bodyStyle"))
                        {
                            styles[usize::from(inside("titleStyle"))].font.color = Some(c);
                        }
                    } else if inside("bg") {
                        page.bg = Some(c);
                    } else if parent == Some("solidFill") && owner == Some("grpSpPr") {
                        if let Some(group) = groups.last_mut() {
                            group.fill = Some(c);
                        }
                    } else if let Some(o) = &mut obj {
                        match (parent, owner) {
                            // Highlights, outlines and underlines are not the glyph fill.
                            (Some("solidFill"), Some("rPr")) => o.run.color = Some(c),
                            (Some("solidFill"), Some("defRPr")) if inside("pPr") => {
                                o.para.color = Some(c)
                            }
                            (Some("solidFill"), Some("defRPr"))
                                if inside("lvl1pPr") || inside("defPPr") =>
                            {
                                o.item.fmt.style.font.color = Some(c);
                            }
                            (Some("fontRef"), _) => o.item.fmt.style.font.color = Some(c),
                            (Some("lnRef"), _) => {
                                o.item.stroke.get_or_insert(c);
                            }
                            _ if inside("spPr") && inside("ln") => o.item.stroke = Some(c),
                            _ if !o.no_fill && (inside("spPr") || inside("fillRef")) => {
                                o.item.fmt.fill = Some(c);
                            }
                            _ => {}
                        }
                    }
                    return Ok(());
                }
                _ => {}
            }
            if let Open(a) = event
                && inside("txStyles")
                && (inside("titleStyle") || inside("bodyStyle"))
            {
                let i = usize::from(inside("titleStyle"));
                match n {
                    "lvl1pPr" => styles[i].align = alignment(a),
                    "defRPr" if last == "lvl1pPr" => font(&mut styles[i].font, a),
                    "buChar" | "buAutoNum" if last == "lvl1pPr" => bullets[i] = true,
                    _ => {}
                }
                return Ok(());
            }
            match (n, event) {
                ("AlternateContent", Close)
                    if ole_alternate.is_some_and(|(d, _)| d == path.len()) =>
                {
                    ole_alternate = None
                }
                ("Fallback" | "extLst" | "transition", Open(_)) => skip = Some(path.len() + 1),
                (_, e) if inside("timing") => {
                    if root == "sld" {
                        timing.read(&mut page, n, path, e);
                    }
                }
                ("sld" | "sldLayout", Open(a)) => {
                    page.hide_master = matches!(a.get("showMasterSp"), "0" | "false")
                }
                ("cNvPr", Open(a)) if a.yes("hidden") && inside("spTree") => {
                    // Skip the owning shape (or group), including its searchable text.
                    if let Some(i) = path.iter().rposition(|p| {
                        matches!(
                            p.as_str(),
                            "sp" | "pic" | "cxnSp" | "graphicFrame" | "grpSp"
                        )
                    }) {
                        if path[i] == "grpSp" {
                            groups.pop();
                        } else {
                            obj = None;
                        }
                        skip = Some(i + 1);
                    }
                }
                ("bg", Open(_)) if last == "cSld" => {
                    page.bg = None;
                    page.bg_image = None;
                    page.bg_crop = [0.; 4];
                    page.bg_transparency = 0.;
                }
                ("alphaModFix", Open(a)) if last == "blip" && inside("bg") => {
                    a.image_alpha(&mut page.bg_transparency);
                }
                ("srcRect", Open(a)) if inside("bg") => page.bg_crop = a.crop(),
                ("blip", Open(a)) if inside("bg") => {
                    page.bg_image = self.image(deck, links, a);
                    page.omitted |= page.bg_image.is_none();
                }
                ("contentPart", Open(_)) if inside("spTree") => {
                    page.omitted = true;
                    skip = Some(path.len() + 1);
                }
                ("grpSp", Open(_)) => groups.push(Group::default()),
                ("alpha" | "alphaMod" | "alphaOff", Open(a))
                    if inside("grpSpPr")
                        && inside("solidFill")
                        && !inside("effectLst")
                        && !inside("effectDag") =>
                {
                    if let Some(group) = groups.last_mut() {
                        fill_alpha(&mut group.fill_transparency, n, a.get("val"));
                    }
                }
                ("grpFill", Open(_)) if last == "grpSpPr" => {
                    if let Some((child, parents)) = groups.split_last_mut()
                        && let Some(parent) = parents.last()
                    {
                        child.fill = parent.fill;
                        child.fill_transparency = parent.fill_transparency;
                    }
                }
                ("grpSp", Close) => {
                    groups.pop();
                }
                ("xfrm", Open(a)) => {
                    if let Some(o) = &mut obj {
                        o.geometry.transform = shapes::transform(a);
                    } else if let Some(g) = groups.last_mut() {
                        g.transform = shapes::transform(a);
                    }
                }
                ("off" | "ext" | "chOff" | "chExt", Open(a)) if last == "xfrm" => {
                    let rect = if let Some(o) = &mut obj {
                        &mut o.item.rect
                    } else if let Some(g) = groups.last_mut() {
                        if n.starts_with("ch") {
                            &mut g.inner
                        } else {
                            &mut g.outer
                        }
                    } else {
                        return Ok(());
                    };
                    if n == "off" || n == "chOff" {
                        rect.x = emu(a.get("x"));
                        rect.y = emu(a.get("y"))
                    } else {
                        rect.w = emu(a.get("cx"));
                        rect.h = emu(a.get("cy"))
                    }
                }
                ("sp" | "pic" | "graphicFrame" | "cxnSp", Open(_)) if inside("spTree") => {
                    if obj.is_some() {
                        return Err(BAD.into());
                    }
                    let mut o = Object::default();
                    if n == "pic" {
                        o.missing = Some("画像（未表示）")
                    }
                    if n == "graphicFrame" {
                        o.missing = Some("図表（未表示）")
                    }
                    if n == "cxnSp" {
                        o.geometry.preset = Preset::Connector(1, false);
                    }
                    obj = Some(o);
                }
                ("sp" | "pic" | "graphicFrame" | "cxnSp", Close) => {
                    if let Some(mut o) = obj.take() {
                        if n == "cxnSp"
                            && !o.geometry.hidden_line
                            && o.item.rect.w == 0.
                            && o.item.rect.h == 0.
                        {
                            if o.sites.iter().all(|s| s.0 != 0) {
                                o.item.line = true;
                                pending.push(shapes::Connection {
                                    index: page.items.len(),
                                    geometry: o.geometry,
                                    sites: o.sites,
                                });
                                deck.push(&mut page, o.item)?;
                            } else {
                                page.omitted = true;
                            }
                        } else {
                            o.finish(deck, &mut page, &groups, root != "sld", theme)?;
                        }
                    }
                }
                (_, event) if obj.is_some() => {
                    let o = obj.as_mut().ok_or(BAD)?;
                    match (n, event) {
                        ("cNvPr", Open(a)) => o.item.object = a.get("id").parse().unwrap_or(0),
                        ("stCxn" | "endCxn", Open(a)) if last == "cNvCxnSpPr" => {
                            o.sites[usize::from(n == "endCxn")] = (
                                a.get("id").parse().unwrap_or(0),
                                a.get("idx").parse().unwrap_or(0),
                            );
                        }
                        ("ph", Open(a)) => {
                            o.inherit(a, deck, &page, root == "sldLayout");
                            if a.get("type") == "subTitle" {
                                o.item.bullets = Some(false);
                            }
                            if a.get("type") == "ctrTitle" && root != "sldMaster" {
                                o.item.fmt.style.align.get_or_insert(Align::Center);
                            }
                        }
                        ("prstGeom", Open(a)) => {
                            let name = a.get("prst");
                            if let Some(preset) = shapes::preset(name) {
                                o.geometry.preset = preset;
                            }
                            if name == "lineInv" {
                                o.geometry.transform.flip_y ^= true;
                            }
                        }
                        ("gd", Open(a)) if last == "avLst" && inside("prstGeom") => {
                            let idx = match a.get("name") {
                                "adj" | "adj1" => 0,
                                "adj2" => 1,
                                "adj3" => 2,
                                _ => return Ok(()),
                            };
                            if let Some(val) = a.get("fmla").strip_prefix("val ")
                                && let Ok(v) = val.trim().parse::<i32>()
                            {
                                o.geometry.adjust[idx] = Some(v as f64 / 100000.);
                            }
                        }
                        ("ln", Open(a)) if last == "spPr" => {
                            o.item.weight = shapes::width(a);
                        }
                        ("headEnd" | "tailEnd", Open(a)) if last == "ln" => {
                            o.geometry.ends[usize::from(n == "tailEnd")] = shapes::end(a);
                        }
                        ("prstDash", Open(a)) if last == "ln" => o.item.dash = shapes::dash(a),
                        ("noFill", Open(_)) if last == "ln" && inside("spPr") => {
                            o.geometry.hidden_line = true
                        }
                        ("lnRef", Open(a)) => {
                            let idx = a.get("idx").parse::<usize>().unwrap_or(0);
                            if idx == 0 || o.geometry.hidden_line {
                                skip = Some(path.len() + 1);
                            } else if o.item.weight == 0. {
                                o.item.weight =
                                    theme.line_widths.get(idx - 1).copied().unwrap_or_default();
                            }
                        }
                        ("chart" | "relIds", Open(a)) if inside("graphicFrame") => {
                            let frame = o.frame(&groups);
                            let graph = n == "chart";
                            o.missing = Some(if graph {
                                "グラフ（未表示）"
                            } else {
                                "SmartArt（未表示）"
                            });
                            if frame.valid() && frame.w >= 24. && frame.h >= 24. {
                                let result = if graph {
                                    self.data(links, a.rel_id(), "chart")
                                        .and_then(|xml| chart::draw(&xml, frame, theme))
                                } else {
                                    self.data(links, a.get("dm"), "diagramData")
                                        .and_then(|xml| {
                                            let layout =
                                                self.data(links, a.get("lo"), "diagramLayout").ok();
                                            diagram::draw(&xml, layout.as_deref(), frame, theme)
                                        })
                                };
                                o.figures = result.unwrap_or_default();
                            }
                        }
                        ("oleObj" | "audioFile" | "videoFile", Open(_)) => {
                            page.omitted = true;
                            if n == "oleObj"
                                && let Some(i) = path.iter().rposition(|p| p == "AlternateContent")
                            {
                                ole_alternate = Some((i + 1, page.items.len()));
                            }
                            o.missing = Some(EMBEDDED);
                            skip = Some(path.len() + 1);
                        }
                        ("blipFill", Open(_)) if o.item.table => {
                            // Cells are represented as text, never as one frame-sized image.
                            page.omitted = true;
                            skip = Some(path.len() + 1);
                        }
                        ("alphaModFix", Open(a))
                            if last == "blip" && !inside("txBody") && !inside("buBlip") =>
                        {
                            a.image_alpha(&mut o.item.fmt.image_transparency);
                        }
                        ("srcRect", Open(a)) if inside("blipFill") && !inside("txBody") => {
                            o.item.fmt.crop = a.crop()
                        }
                        ("blip", Open(a)) if !inside("txBody") && !inside("buBlip") => {
                            o.item.image = self.image(deck, links, a);
                            o.missing = o.item.image.is_none().then_some("画像（未表示）")
                        }
                        ("tbl", Open(_)) => {
                            o.item.table = true;
                            o.missing = None;
                            o.item.fmt.style = Default::default();
                            o.item.bullets = Some(false);
                            o.item.anchor = None;
                            o.item.title = false;
                            o.inherited_fill = None;
                            page.omitted = true;
                        }
                        ("tr", Open(_)) if o.item.table => {
                            if o.table_row {
                                o.append("\n")?;
                            }
                            o.table_row = true;
                            o.table_cell = false;
                        }
                        ("tc", Open(_)) if o.item.table => {
                            if o.table_cell {
                                o.append("\t")?;
                            }
                            o.table_cell = true;
                            o.new_line = false;
                        }
                        ("bodyPr", Open(a)) if !a.get("anchor").is_empty() => {
                            o.item.anchor = Some(match a.get("anchor") {
                                "ctr" => TextAnchor::Center,
                                "b" => TextAnchor::Bottom,
                                _ => TextAnchor::Top,
                            });
                        }
                        ("p", Open(_)) if last == "txBody" => {
                            if o.new_line {
                                o.append("\n")?;
                            }
                            o.new_line = true;
                            o.prefix = o.item.bullets.unwrap_or(false);
                            o.para = Font::default();
                        }
                        ("pPr" | "lvl1pPr", Open(a)) => {
                            if let Some(align) = alignment(a) {
                                o.item.fmt.style.align = Some(align);
                            }
                        }
                        ("fld", Open(a)) => {
                            o.run = Font::default();
                            o.slide_number =
                                inside("txBody") && a.get("type").eq_ignore_ascii_case("slidenum");
                        }
                        ("fld", Close) => {
                            if std::mem::take(&mut o.slide_number) {
                                if std::mem::take(&mut o.prefix) {
                                    o.append("• ")?;
                                }
                                if root == "sld" {
                                    let number = self.first_number + deck.pages.len() as i64;
                                    o.append(&number.to_string())?;
                                } else {
                                    // Save the byte and UTF-16 positions for text and font runs.
                                    o.number_fields.push((o.item.text.len(), o.units));
                                    o.append("#")?;
                                }
                            }
                            o.run = Font::default();
                        }
                        ("r", Open(_) | Close) => o.run = Font::default(),
                        ("rPr", Open(a)) => font(&mut o.run, a),
                        ("defRPr", Open(a)) if inside("pPr") => font(&mut o.para, a),
                        ("defRPr", Open(a)) if last == "lvl1pPr" || last == "defPPr" => {
                            font(&mut o.item.fmt.style.font, a)
                        }
                        ("ea" | "latin", Open(a)) if last == "rPr" => {
                            let family = a.get("typeface");
                            if !family.is_empty()
                                && !family.starts_with('+')
                                && family.len() <= 128
                                && (n == "ea" || o.run.family.is_none())
                            {
                                o.run.family = Some(family.into());
                            }
                        }
                        ("grpFill", Open(_)) if last == "spPr" => {
                            if let Some(group) = groups.last().filter(|g| g.fill.is_some()) {
                                o.item.fmt.fill = group.fill;
                                o.item.fill_transparency = group.fill_transparency;
                            } else {
                                o.no_fill = true;
                                page.omitted = true;
                            }
                        }
                        ("noFill" | "blipFill", Open(_)) if last == "spPr" => {
                            o.no_fill = true;
                            o.item.fmt.fill = None;
                        }
                        ("gs", Open(_)) if inside("spPr") && !inside("ln") => {
                            o.item.fill_transparency = 0.;
                        }
                        ("gs", Close) if inside("spPr") && !inside("ln") => {
                            // Approximate a gradient with one fill. Include opaque stops.
                            o.gradient.0 += o.item.fill_transparency;
                            o.gradient.1 += 1;
                            o.item.fill_transparency = o.gradient.0 / o.gradient.1 as f32;
                        }
                        ("alpha" | "alphaMod" | "alphaOff", Open(a))
                            if matches!(last, "srgbClr" | "schemeClr" | "sysClr" | "prstClr") =>
                        {
                            let mut parents = path.iter().rev().skip(1).map(String::as_str);
                            if matches!(
                                (parents.next(), parents.next()),
                                (Some("solidFill"), Some("spPr")) | (Some("fillRef"), _)
                            ) || (inside("gs") && inside("spPr") && !inside("ln"))
                            {
                                fill_alpha(&mut o.item.fill_transparency, n, a.get("val"));
                            }
                        }
                        ("fillRef", Open(a))
                            if o.no_fill || a.get("idx") == "0" || o.item.fmt.fill.is_some() =>
                        {
                            // Direct formatting takes precedence over the theme reference.
                            skip = Some(path.len() + 1);
                        }
                        ("buChar" | "buAutoNum" | "buNone", Open(_)) if last == "pPr" => {
                            o.prefix = n != "buNone"
                        }
                        ("buChar" | "buAutoNum" | "buNone", Open(_)) if last == "lvl1pPr" => {
                            o.item.bullets = Some(n != "buNone")
                        }
                        ("br", Open(_)) if inside("txBody") => o.append("\n")?,
                        ("t", Text(s)) if inside("txBody") && !o.slide_number => {
                            if std::mem::take(&mut o.prefix) {
                                o.append("• ")?;
                            }
                            o.append(s)?;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            Ok(())
        })?;
        shapes::connect(&mut page, pending)?;
        if root == "sldMaster" {
            for item in page.items.iter_mut().filter(|s| {
                s.placeholder.is_some_and(|ph| {
                    matches!(
                        ph.kind,
                        PlaceholderKind::Body | PlaceholderKind::Object | PlaceholderKind::Title
                    )
                })
            }) {
                let i = usize::from(item.title);
                item.fmt.style.inherit(styles[i].clone());
                item.bullets.get_or_insert(bullets[i]);
            }
            let [body, title] = styles;
            page.text_styles = Some(Box::new([(body, bullets[0]), (title, bullets[1])]));
        }
        if !page.effects.is_empty() {
            let ids: HashSet<_> = page.items.iter().map(|s| s.object).collect();
            page.effects.retain(|e| ids.contains(&e.target));
        }
        Ok(page)
    }
}

pub(crate) fn parse<R: Read + Seek>(mut pkg: Package<R>, main: &str, xml: &str) -> Res<Deck> {
    let links = pkg.links(main)?;
    let mut slides = Vec::new();
    let mut used = HashSet::new();
    let (mut w, mut h) = (960., 720.);
    let mut first_number = 1;
    walk(xml, "presentation", |n, path, event| {
        match (n, event) {
            ("presentation", Open(a)) if path.is_empty() => {
                first_number = a.get("firstSlideNum").parse::<i32>().unwrap_or(1);
            }
            ("sldSz", Open(a)) if path.len() == 1 => {
                w = emu(a.get("cx"));
                h = emu(a.get("cy"));
            }
            ("sldId", Open(a)) if path.len() == 2 && path[1] == "sldIdLst" => {
                if slides.len() >= MAX_PAGES {
                    return Err(LARGE.into());
                }
                let (kind, name) = links.get(a.rel_id()).ok_or(BAD)?;
                if kind != "slide" || !used.insert(name) {
                    return Err(BAD.into());
                }
                slides.push(name);
            }
            _ => {}
        }
        Ok(())
    })?;
    if slides.is_empty() {
        return Err(BAD.into());
    }
    let mut deck = Deck::new(w, h)?;
    deck.pictures.expected = pkg.image_count();
    let mut reader = Reader {
        pkg,
        first_number: i64::from(first_number),
        images: HashMap::new(),
        templates: HashMap::new(),
        themes: Vec::new(),
    };
    for path in slides {
        let links = reader.pkg.links(path)?;
        let xml = reader.pkg.part(path)?;
        let mut mapping = Mapping::default();
        mapping.inherit(&xml, "sld")?;
        let mut omitted = mapping.override_colors(&mut reader.pkg, &links).is_err();
        let parent = if let Some(layout) = related(&links, "slideLayout") {
            match reader.template(&mut deck, layout, false, mapping) {
                Ok(i) => Some(i),
                Err(e) if e == LARGE => return Err(e),
                Err(_) => {
                    omitted = true;
                    None
                }
            }
        } else {
            None
        };
        let theme = parent
            .map(|i| reader.themes[i].clone())
            .unwrap_or_else(|| mapping.apply(Palette::default()));
        let mut page = reader.read(&mut deck, &xml, "sld", &links, parent, &theme)?;
        page.omitted |= omitted;
        deck.pages.push(page);
    }
    deck.resolve_numbers(reader.first_number)?;
    Ok(deck)
}
