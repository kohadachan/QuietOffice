// PowerPoint 97–2003. Only resolve slides in the current presentation.
use crate::{
    LARGE,
    cfb::{LOCKED, long, word},
    office_art::{crop_property, picture_store, record},
    slides::animation::{Action, Effect, MAX_EFFECTS},
    slides::geometry::{Geometry, Group, Preset},
    slides::{Bounds, Deck, MAX_PAGES, Res, Shape, Slide, TextAnchor},
    word::{Align, MAX_TEXT},
};
use std::collections::{HashMap, HashSet};
pub(crate) const BAD: &str = "ppt のスライドまたは保存位置の情報が壊れています";

fn at(data: &[u8], offset: usize, kind: usize) -> Res<&[u8]> {
    let mut tail = data.get(offset..).ok_or(BAD)?;
    let (_, tag, body) = record(&mut tail).ok_or(BAD)?;
    if tag != kind {
        return Err(BAD.into());
    }
    Ok(body)
}
pub(crate) fn current_edit(user: &[u8]) -> Res<usize> {
    let header = at(user, 0, 0xff6)?;
    match long(header, 4)? {
        0xe391c05f => long(header, 8),
        0xf3d1c4df => Err(LOCKED.into()),
        _ => Err(BAD.into()),
    }
}

// Walk the edit chain backwards. Newer directory entries win even if the
// corresponding slide is physically earlier than the last saved document.
fn directory(data: &[u8], mut pos: usize) -> Res<(usize, HashMap<usize, usize>)> {
    let mut map = HashMap::new();
    let mut total = 0usize;
    let mut root = 0;
    for depth in 0..4096 {
        let edit = at(data, pos, 0xff5)?;
        if edit.len() >= 32 && long(edit, 28)? != 0 {
            return Err(LOCKED.into());
        }
        if depth == 0 {
            root = long(edit, 16)?;
        }
        let previous = long(edit, 8)?;
        let dir = long(edit, 12)?;
        if dir >= pos || previous >= pos {
            return Err(BAD.into());
        }
        let mut bytes = at(data, dir, 0x1772)?;
        while !bytes.is_empty() {
            let info = long(bytes, 0)?;
            let start = info & 0xfffff;
            let count = info >> 20;
            if count == 0 {
                return Err(BAD.into());
            }
            total += count;
            if total > 250000 {
                return Err(LARGE.into());
            }
            for i in 0..count {
                let offset = long(bytes, 4 + i * 4)?;
                if offset >= dir {
                    return Err(BAD.into());
                }
                map.entry(start + i).or_insert(offset);
            }
            bytes = &bytes[4 + 4 * count..];
        }
        if previous == 0 {
            return Ok((root, map));
        }
        pos = previous;
    }
    Err(LARGE.into())
}

#[derive(Default)]
struct Text {
    title: bool,
    value: String,
    fields: Vec<(usize, bool)>,
}
impl Text {
    fn header(data: &[u8]) -> Res<Self> {
        Ok(Self {
            title: matches!(long(data, 0)?, 0 | 6),
            ..Default::default()
        })
    }
    fn field(&mut self, tag: usize, data: &[u8]) -> Res<()> {
        if self.fields.len() >= 256 {
            return Err(LARGE.into());
        }
        self.fields.push((long(data, 0)?, tag == 0xfd8));
        Ok(())
    }
    fn resolve(mut self, number: usize) -> String {
        if self.fields.is_empty() {
            return self.value;
        }
        // Record positions are UTF-16 offsets in the original run.
        self.fields.sort_unstable();
        let mut pos = 0;
        let mut out = String::new();
        let number = number.to_string();
        for ch in self.value.chars() {
            match self.fields.binary_search_by_key(&pos, |f| f.0) {
                Ok(i) if self.fields[i].1 => out.push_str(&number),
                Ok(_) if ch == '*' => {}
                _ => out.push(ch),
            }
            pos += ch.len_utf16();
        }
        out
    }
    fn append(&mut self, kind: usize, data: &[u8]) -> Res<()> {
        if data.len() > 131072 {
            return Err(LARGE.into());
        }
        let s = if kind == 0xfa0 {
            if !data.len().is_multiple_of(2) {
                return Err(BAD.into());
            }
            let units: Vec<_> = data
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            data.iter().map(|&b| char::from(b)).collect()
        };
        self.value
            .extend(s.chars().filter(|&c| c != '\0').map(|c| match c {
                '\r' | '\u{b}' => '\n',
                _ => c,
            }));
        if self.value.len() > 65536 {
            return Err(LARGE.into());
        }
        Ok(())
    }
}
struct Outline {
    id: usize,
    texts: Vec<Text>,
}
fn order(mut data: &[u8]) -> Res<Vec<Outline>> {
    let mut list = Vec::<Outline>::new();
    let (mut count, mut bytes) = (0, 0);
    while !data.is_empty() {
        let (_, kind, b) = record(&mut data).ok_or(BAD)?;
        match kind {
            0x3f3 => {
                if list.len() >= MAX_PAGES {
                    return Err(LARGE.into());
                }
                list.push(Outline {
                    id: long(b, 0)?,
                    texts: Vec::new(),
                });
            }
            0xf9f => {
                count += 1;
                if count > 25000 {
                    return Err(LARGE.into());
                }
                list.last_mut().ok_or(BAD)?.texts.push(Text::header(b)?);
            }
            0xfd8 | 0xff7..=0xffa | 0x1015 => {
                if let Some(t) = list.last_mut().and_then(|o| o.texts.last_mut()) {
                    t.field(kind, b)?;
                }
            }
            0xfa0 | 0xfa8 => {
                let text = list
                    .last_mut()
                    .and_then(|o| o.texts.last_mut())
                    .ok_or(BAD)?;
                let old = text.value.len();
                text.append(kind, b)?;
                bytes += text.value.len() - old;
                if bytes > MAX_TEXT {
                    return Err(LARGE.into());
                }
            }
            _ => {}
        }
    }
    if list.is_empty() {
        return Err(BAD.into());
    }
    Ok(list)
}

// Client anchors are top/left/right/bottom in 576 units per inch. Group
// bounds and child anchors use the OfficeArt left/top/right/bottom order.
fn bounds(d: &[u8], client: bool) -> Res<Bounds> {
    let coords = |i: usize| -> Res<f64> {
        if client && d.len() == 8 {
            Ok(word(d, i * 2)? as i16 as f64 / 6.)
        } else {
            Ok(long(d, i * 4)? as i32 as f64 / 6.)
        }
    };
    let (x, y) = if client {
        (coords(1)?, coords(0)?)
    } else {
        (coords(0)?, coords(1)?)
    };
    Ok(Bounds {
        x,
        y,
        w: (coords(2)? - x).max(0.),
        h: (coords(3)? - y).max(0.),
    })
}
fn rgb(value: usize) -> u32 {
    ((value as u32 & 0xff) << 16) | (value as u32 & 0xff00) | ((value as u32 >> 16) & 255)
}
fn paint(value: usize, scheme: &[u8]) -> Option<u32> {
    match value >> 24 {
        // PaletteRGB and SystemRGB carry a full color, unlike the index forms.
        0 | 2 | 4 => Some(rgb(value)),
        8 => long(scheme, (value & 255) * 4).ok().map(rgb),
        _ => None,
    }
}

#[derive(Default)]
struct Images<'a> {
    store: Vec<Option<&'a [u8]>>,
    loaded: HashMap<usize, Option<usize>>,
}
impl Images<'_> {
    fn get(&mut self, deck: &mut Deck, index: usize) -> Option<usize> {
        let bytes = (*self.store.get(index.checked_sub(1)?)?)?;
        *self
            .loaded
            .entry(index)
            .or_insert_with(|| deck.pictures.add(bytes))
    }
}
// MS-PPT AnimationInfoContainer. Sound data and embedded objects are never opened.
fn animation(mut bytes: &[u8]) -> Option<(i16, Effect, u8)> {
    let (_, 0xff1, b) = record(&mut bytes)? else {
        return None;
    };
    if b.len() != 28 || b[20] == 0 {
        return None;
    }
    let order = word(b, 16).ok()? as i16;
    if order < 0 {
        return None;
    }
    let action = match b[21] {
        0 => Action::Appear,
        6 => Action::Fade,
        12 => match b[22] {
            0 => Action::Fly(-1., 0.),
            1 => Action::Fly(0., -1.),
            2 => Action::Fly(1., 0.),
            3 => Action::Fly(0., 1.),
            _ => return None,
        },
        _ => return None,
    };
    let start = if (b[4] >> 2) & 3 == 1 {
        (long(b, 12).ok()? as i32).max(0) as u32
    } else {
        0
    };
    Some((
        order,
        Effect {
            target: 0,
            action,
            out: false,
            start,
            duration: 450,
        },
        b[23],
    ))
}
// OfficeArt MSOSPT uses consecutive IDs for each family of connectors.
fn preset(id: usize, connector: bool) -> Preset {
    use crate::slides::geometry::{Direction::*, Preset::*};
    match id {
        20 | 32 => Connector(1, false),
        33..=36 => Connector((id - 31) as u8, false),
        37..=40 => Connector((id - 35) as u8, true),
        _ if connector => Connector(1, false),
        2 | 176 => Round,
        3 | 120 => Oval,
        4 | 110 => Diamond,
        5 | 127 => Triangle,
        6 => RightTriangle,
        7 => Parallel,
        111 => InputOutput,
        8 => Trapezoid,
        9 => Hexagon,
        117 => Preparation,
        10 => Octagon,
        11 => Plus,
        12 => Star,
        13 => Arrow(Right, false),
        15 => HomePlate,
        55 => Chevron,
        56 => Pentagon,
        66 => Arrow(Left, false),
        67 => Arrow(Down, false),
        68 => Arrow(Up, false),
        69 => Arrow(Right, true),
        70 => Arrow(Down, true),
        114 => Document,
        116 => Terminator,
        _ => Rect,
    }
}
struct Drawing<'a, 'b> {
    deck: &'a mut Deck,
    page: &'a mut Slide,
    images: &'a mut Images<'b>,
    texts: &'a mut [Text],
    scheme: &'a [u8],
    effects: Vec<(i16, Effect, u8)>,
    number: usize,
}
impl Drawing<'_, '_> {
    fn text(&mut self, mut records: &[u8]) -> Res<Text> {
        let mut text = Text::default();
        while !records.is_empty() {
            let (_, tag, b) = record(&mut records).ok_or(BAD)?;
            match tag {
                0xf9e => {
                    let index = long(b, 0)?;
                    if let Some(reference) = self.texts.get_mut(index) {
                        text = std::mem::take(reference)
                    } else {
                        self.page.omitted = true;
                    }
                }
                0xf9f => text.title = Text::header(b)?.title,
                0xfa0 | 0xfa8 => text.append(tag, b)?,
                0xfd8 | 0xff7..=0xffa | 0x1015 => text.field(tag, b)?,
                _ => {}
            }
        }
        Ok(text)
    }
    fn shapes(
        &mut self,
        mut records: &[u8],
        depth: usize,
        groups: &mut Vec<Group>,
        parent_hidden: bool,
    ) -> Res<()> {
        if depth > 32 {
            return Err(LARGE.into());
        }
        let parents = groups.len();
        let mut group_hidden = parent_hidden;
        while !records.is_empty() {
            let (_, tag, mut body) = record(&mut records).ok_or(BAD)?;
            if matches!(tag, 0xf002 | 0xf003) {
                self.shapes(body, depth + 1, groups, group_hidden)?;
                continue;
            }
            if tag != 0xf004 {
                continue;
            }
            let mut item = Shape::default();
            let mut geometry = Geometry {
                office_art: true,
                ..Default::default()
            };
            let mut basic = false;
            let mut hidden = false;
            let mut effect = None;
            let (mut inner, mut anchor, mut pic) = (None, None, None);
            let mut fill_image = None;
            let (mut background, mut external, mut no_fill) = (false, false, false);
            while !body.is_empty() {
                let (instance, kind, mut b) = record(&mut body).ok_or(BAD)?;
                match kind {
                    0xf009 => inner = Some(bounds(b, false)?),
                    0xf00a => {
                        item.object = long(b, 0)? as u32;
                        let flags = long(b, 4)?;
                        background = flags & 0x400 != 0;
                        geometry.transform.flip_x = flags & 0x40 != 0;
                        geometry.transform.flip_y = flags & 0x80 != 0;
                        geometry.preset = preset(instance, flags & 0x100 != 0);
                        basic = matches!(instance, 1 | 109) || geometry.preset != Preset::Rect;
                    }
                    0xf00b | 0xf121 | 0xf122 => {
                        for prop in b.get(..6 * instance).ok_or(BAD)?.chunks_exact(6) {
                            let value = long(prop, 2)?;
                            let id = word(prop, 0)?;
                            match id & 0x3fff {
                                4 => {
                                    geometry.transform.degrees =
                                        (value as i32 as f64 / 65536.) % 360.
                                }
                                k @ 0x147..=0x149 => {
                                    geometry.adjust[k - 0x147] = Some(value as i32 as f64 / 21600.)
                                }
                                k @ 0x100..=0x103 if id & 0x8000 == 0 => {
                                    crop_property(&mut item.fmt.crop, k, value)
                                }
                                0x104 if id & 0x8000 == 0 && value > 0 => pic = Some(value),
                                0x186 if id & 0x8000 == 0 && value > 0 => fill_image = Some(value),
                                0x181 => item.fmt.fill = paint(value, self.scheme),
                                0x182 if value <= 65536 => {
                                    item.fill_transparency = 1. - value as f32 / 65536.
                                }
                                0x3bf if value & 0x20000 != 0 => hidden = value & 2 != 0,
                                0x1bf => no_fill = value & 0x100010 == 0x100000,
                                0x1c0 => item.stroke = paint(value, self.scheme),
                                0x1cb if value > 0 => {
                                    item.weight = (value as f32 / 9525.).clamp(0.25, 96.)
                                }
                                0x1ce if value <= 10 => item.dash = value as u8,
                                k @ 0x1d0..=0x1d1 if value <= 5 => {
                                    geometry.ends[k - 0x1d0].kind = value as u8
                                }
                                k @ 0x1d2..=0x1d5 if value <= 2 => {
                                    let end = &mut geometry.ends[(k - 0x1d2) / 2];
                                    let level = value as i8 - 1;
                                    if k & 1 == 0 {
                                        end.width = level;
                                    } else {
                                        end.length = level;
                                    }
                                }
                                0x1ff if value & 0x80000 != 0 => {
                                    geometry.hidden_line = value & 8 == 0
                                }
                                0x87 => {
                                    item.anchor = Some(match value {
                                        1 | 4 => TextAnchor::Center,
                                        2 | 5 | 7 | 9 => TextAnchor::Bottom,
                                        _ => TextAnchor::Top,
                                    })
                                }
                                _ => {}
                            }
                        }
                    }
                    0xf010 | 0xf00f => anchor = Some(bounds(b, kind == 0xf010)?),
                    0xf00d => {
                        let t = self.text(b)?;
                        item.title = t.title;
                        self.page.omitted |= t.fields.iter().any(|f| !f.1);
                        item.text = t.resolve(self.number);
                    }
                    0xf011 => {
                        while let Some((_, tag, payload)) = record(&mut b) {
                            external |= tag == 0xbc1;
                            if tag == 0x1014 {
                                effect = animation(payload);
                            }
                        }
                    }
                    _ => {}
                }
            }
            // Consume hidden shapes' outline references before skipping them.
            // Otherwise their text would reappear as unpositioned paragraphs.
            if inner.is_some() {
                group_hidden = parent_hidden || hidden;
            }
            if hidden || group_hidden {
                continue;
            }
            if let Some(mut r) = anchor {
                // OfficeArt anchors in a portrait quadrant have already traded
                // width and height. Undo that swap around the saved center.
                let angle = &mut geometry.transform.degrees;
                if (45.0..135.0).contains(&angle.rem_euclid(180.)) {
                    let delta = (r.w - r.h) * 0.5;
                    r.x += delta;
                    r.y -= delta;
                    std::mem::swap(&mut r.w, &mut r.h);
                }
                // Binary PowerPoint applies reflection after rotation.
                if geometry.transform.flip_x != geometry.transform.flip_y {
                    *angle = -*angle;
                }
                if !r.valid() {
                    return Err(BAD.into());
                }
                if let Some(inner) = inner {
                    groups.truncate(parents);
                    groups.push(Group {
                        inner,
                        outer: r,
                        transform: geometry.transform,
                        ..Default::default()
                    });
                    continue;
                }
                item.rect = r;
            } else if inner.is_some() {
                continue;
            }
            if no_fill {
                item.fmt.fill = None;
            } else {
                pic = pic.or(fill_image);
            }
            if background {
                self.page.bg = item.fmt.fill.or(self.page.bg);
                if let Some(index) = pic {
                    self.page.bg_crop = item.fmt.crop;
                    self.page.bg_image = self.images.get(self.deck, index);
                    self.page.omitted |= self.page.bg_image.is_none();
                }
                continue;
            }
            if let Some(index) = pic {
                item.image = self.images.get(self.deck, index);
                if item.image.is_none() {
                    self.page.omitted = true;
                    if item.text.is_empty() {
                        item.notice("画像（未表示）");
                    }
                }
            }
            if external {
                self.page.omitted = true;
                if item.text.is_empty() && item.image.is_none() {
                    item.notice("埋め込みオブジェクト（未表示）");
                }
            }
            if basic && item.fmt.fill.is_none() && item.stroke.is_none() && item.image.is_none() {
                item.stroke = paint(0x08000001, self.scheme).or(Some(0x506278));
            }
            geometry.place(&mut item, groups)?;
            if item.image.is_none()
                && item.text.is_empty()
                && item.fmt.fill.is_none()
                && item.stroke.is_none()
                && !item.line
            {
                continue;
            }
            if item.title {
                item.anchor.get_or_insert(TextAnchor::Center);
                item.fmt.style.align = Some(Align::Center);
            }
            if let Some((order, mut fx, after)) = effect
                && item.object != 0
                && self.effects.len() < MAX_EFFECTS
            {
                fx.target = item.object;
                self.effects.push((order, fx, after));
            }
            self.deck.push(self.page, item)?;
        }
        groups.truncate(parents);
        Ok(())
    }
}

pub(crate) fn parse(
    data: &[u8],
    edit: usize,
    load_images: impl FnOnce() -> Option<Vec<u8>>,
) -> Res<Deck> {
    let (root, offsets) = directory(data, edit)?;
    let mut doc = at(data, *offsets.get(&root).ok_or(BAD)?, 0x3e8)?;
    let mut list = None;
    let mut group = None;
    let (mut w, mut h) = (960., 720.);
    let mut first_number = 1;
    while !doc.is_empty() {
        let (instance, tag, b) = record(&mut doc).ok_or(BAD)?;
        match tag {
            0x3e9 => {
                w = long(b, 0)? as f64 / 6.;
                h = long(b, 4)? as f64 / 6.;
                if let Ok(n @ 0..=9999) = word(b, 32) {
                    first_number = n;
                }
            }
            0x40b => group = Some(b),
            0xff0 if instance == 0 => list = Some(b),
            _ => {}
        }
    }
    let list = order(list.ok_or(BAD)?)?;
    let mut deck = Deck::new(w, h)?;
    let stream = group.and_then(|_| load_images()).unwrap_or_default();
    let mut images = Images::default();
    if let Some(mut b) = group {
        images.store = picture_store(&stream, &mut b).unwrap_or_default();
        deck.pictures.expected = images.store.len();
    }
    let mut used = HashSet::new();
    let mut remaining = data.len();
    for mut outline in list {
        let number = first_number + deck.pages.len();
        let offset = *offsets.get(&outline.id).ok_or(BAD)?;
        if !used.insert(offset) {
            return Err(BAD.into());
        }
        let mut slide = at(data, offset, 0x3ee)?;
        remaining = remaining.checked_sub(slide.len()).ok_or(BAD)?;
        let mut page = Slide::default();
        let mut drawing = None;
        let mut scheme = &[][..];
        while !slide.is_empty() {
            let (_, kind, b) = record(&mut slide).ok_or(BAD)?;
            match kind {
                0x40c => drawing = Some(b),
                0x7f0 => scheme = b,
                _ => {}
            }
        }
        if let Some(records) = drawing {
            let mut drawing = Drawing {
                deck: &mut deck,
                page: &mut page,
                images: &mut images,
                texts: &mut outline.texts,
                scheme,
                effects: Vec::new(),
                number,
            };
            drawing.shapes(records, 0, &mut Vec::new(), false)?;
            drawing.effects.sort_by_key(|e| e.0);
            for (_, fx, after) in drawing.effects {
                page.schedule(fx, false);
                if matches!(after, 2 | 3) {
                    page.schedule(
                        Effect {
                            action: Action::Appear,
                            out: true,
                            start: if after == 2 { 350 } else { 0 },
                            ..fx
                        },
                        false,
                    );
                }
            }
        }
        // Some producers provide outline text without drawing anchors.
        let count = outline.texts.iter().filter(|t| !t.value.is_empty()).count();
        for (i, t) in outline
            .texts
            .into_iter()
            .filter(|t| !t.value.is_empty())
            .enumerate()
        {
            let height = h * 0.9 / count as f64;
            let r = Bounds {
                x: 0.05 * w,
                y: 0.05 * h + i as f64 * height,
                w: 0.9 * w,
                h: height,
            };
            deck.push(
                &mut page,
                Shape {
                    title: t.title,
                    text: t.resolve(number),
                    rect: r,
                    ..Default::default()
                },
            )?;
            page.omitted = true;
        }
        deck.pages.push(page);
    }
    Ok(deck)
}
