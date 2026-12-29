// Word 97–2003. Read only the main story, in CP order (including fast saves).
use crate::{
    LARGE,
    cfb::{LOCKED, long, word},
    office_art::{blip, crop_property, picture_store, record},
    word::{Align, Anchor, Font, Format, Kind, MAX_TEXT, Page, ParagraphStyle, Run, Word},
};
use std::collections::HashMap;
type Res<T> = Result<T, String>;
pub(crate) const BAD: &str = "doc の本文または位置情報が壊れています";
pub(crate) fn table_index(data: &[u8]) -> Res<usize> {
    if word(data, 0)? != 0xa5ec || word(data, 2)? < 0xc1 {
        return Err("Word 97 より前の doc または未対応の形式です".into());
    }
    let flags = word(data, 10)?;
    if flags & 0x8100 != 0 {
        return Err(LOCKED.into());
    }
    if word(data, 32)? != 14 || word(data, 62)? != 22 || word(data, 152)? < 34 {
        return Err(BAD.into());
    }
    Ok((flags >> 9) & 1)
}

fn part<'a>(data: &[u8], table: &'a [u8], index: usize) -> Res<&'a [u8]> {
    let i = 154 + index * 8;
    let start = long(data, i)?;
    let len = long(data, i + 4)?;
    if len == 0 {
        return Ok(&[]);
    }
    table.get(start..start + len).ok_or_else(|| BAD.into())
}
fn pieces(mut clx: &[u8]) -> Res<&[u8]> {
    while clx.first() == Some(&1) {
        clx = clx.get(3 + word(clx, 1)?..).ok_or(BAD)?;
    }
    if clx.first() != Some(&2) {
        return Err(BAD.into());
    }
    let size = long(clx, 1)?;
    if size < 16 || !(size - 4).is_multiple_of(12) || size > 12_000_004 {
        return Err(BAD.into());
    }
    let plc = clx.get(5..5 + size).ok_or(BAD)?;
    if long(plc, 0)? != 0 {
        return Err(BAD.into());
    }
    Ok(plc)
}
fn expand(b: u8) -> u16 {
    // MS-DOC FcCompressed differs from Windows-1252 for a few control codes.
    const MAP: [u16; 32] = [
        128, 129, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
        0x152, 141, 142, 143, 144, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc,
        0x2122, 0x161, 0x203a, 0x153, 157, 158, 0x178,
    ];
    if (128..160).contains(&b) {
        MAP[b as usize - 128]
    } else {
        b as u16
    }
}
fn interval(plc: &[u8], count: usize, fc: usize) -> Option<usize> {
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if long(plc, 4 * (mid + 1)).ok()? <= fc {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    (lo < count && long(plc, lo * 4).ok()? <= fc).then_some(lo)
}
// Locate the formatting run containing this file offset. FKP pages are 512 bytes.
fn props<'a>(
    data: &'a [u8],
    bte: &[u8],
    fc: usize,
    paragraph: bool,
    end: &mut usize,
) -> Option<&'a [u8]> {
    let n = bte.len().checked_sub(4)? / 8;
    let i = interval(bte, n, fc)?;
    let base = (long(bte, (n + 1 + i) * 4).ok()? & 0x3fffff) * 512;
    let page = data.get(base..base + 512)?;
    let count = page[511] as usize;
    let j = interval(page, count, fc)?;
    *end = long(page, 4 * (j + 1)).ok()?;
    let offset = 2 * (*page.get(4 * (count + 1) + j * if paragraph { 13 } else { 1 })? as usize);
    if offset == 0 {
        return None;
    }
    let length = *page.get(offset)? as usize;
    if !paragraph {
        return page.get(offset + 1..offset + 1 + length);
    }
    if length == 0 {
        let size = 2 * (*page.get(offset + 1)? as usize);
        page.get(offset + 2..offset + 2 + size)
    } else {
        page.get(offset + 1..offset + 2 * length)
    }
}
fn operand(mut rest: &[u8], wanted: usize) -> Option<&[u8]> {
    while rest.len() >= 3 {
        let code = word(rest, 0).ok()?;
        rest = &rest[2..];
        let size = match code >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            6 if code == 0xd608 => 1 + word(rest, 0).ok()?,
            6 => 1 + rest[0] as usize,
            _ => 3,
        };
        if code == wanted {
            return rest.get(..size);
        }
        rest = rest.get(size..)?;
    }
    None
}

fn property(rest: &[u8], wanted: usize) -> Option<usize> {
    let data = operand(rest, wanted)?;
    match data.len() {
        1 => Some(data[0] as usize),
        2 => word(data, 0).ok(),
        4 => long(data, 0).ok(),
        _ => None,
    }
}
// PlcfSed associates each section's end CP with properties in WordDocument.
fn sections(data: &[u8], table: &[u8]) -> Res<Vec<(usize, Page)>> {
    let plc = part(data, table, 6).unwrap_or_default();
    let n = plc.len().saturating_sub(4) / 16;
    if n > 4096 {
        return Err(LARGE.into());
    }
    let mut pages = Vec::with_capacity(n);
    let mut bytes = 0;
    for i in 0..n {
        let end = long(plc, (i + 1) * 4)?;
        let fc = long(plc, (n + 1) * 4 + 12 * i + 2)?;
        let sepx = word(data, fc)
            .ok()
            .and_then(|len| data.get(fc + 2..fc + 2 + len))
            .unwrap_or_default();
        bytes += sepx.len();
        if bytes > MAX_TEXT {
            return Err(LARGE.into());
        }
        // Word's binary output attaches the break to the incoming section.
        // The first section needs no break, even when the property is present.
        let mut p = Page {
            continuous: i != 0 && property(sepx, 0x3009) == Some(0),
            ..Default::default()
        };
        p.columns = 1 + property(sepx, 0x500b).unwrap_or(0);
        p.vertical = matches!(property(sepx, 0x5033), Some(1 | 3 | 5));
        let dim = |id| {
            property(sepx, id)
                .map(|v| v as f64 / 15.)
                .filter(|v| (200.0..=4000.).contains(v))
        };
        let margin = |id| property(sepx, id).map(|v| (v as i16).unsigned_abs() as f64 / 15.);
        p.column_gap = margin(0x900c).unwrap_or(p.column_gap);
        p.width = dim(0xb01f).unwrap_or(p.width);
        p.height = dim(0xb020).unwrap_or(p.height);
        p.left = margin(0xb021).unwrap_or(p.left);
        p.right = margin(0xb022).unwrap_or(p.right);
        p.top = margin(0x9023).unwrap_or(p.top);
        p.bottom = margin(0x9024).unwrap_or(p.bottom);
        pages.push((end, p));
    }
    Ok(pages)
}
fn paragraph(bytes: &[u8]) -> ParagraphStyle {
    let indent = |new, old| {
        property(bytes, new)
            .or_else(|| property(bytes, old))
            .map(|n| (n as i16).max(0) as f64 / 15.)
    };
    ParagraphStyle {
        align: match property(bytes, 0x2461).or_else(|| property(bytes, 0x2403)) {
            Some(0) => Some(Align::Left),
            Some(1) => Some(Align::Center),
            Some(2) => Some(Align::Right),
            Some(3) => Some(Align::Justify),
            _ => None,
        },
        left: indent(0x845e, 0x840f),
        right: indent(0x845d, 0x840e),
        before: property(bytes, 0xa413).map(|n| n as f64 / 15.),
        after: property(bytes, 0xa414).map(|n| n as f64 / 15.),
        ..Default::default()
    }
}
fn font(bytes: &[u8]) -> Font {
    let toggle = |id| match property(bytes, id) {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    };
    Font {
        color: property(bytes, 0x6870)
            .filter(|c| *c <= 0xffffff)
            .map(|c| (c as u32).swap_bytes() >> 8),
        bold: toggle(0x0835),
        italic: toggle(0x0836),
        strike: toggle(0x0837),
        underline: property(bytes, 0x2a3e).map(|n| n != 0),
        size: property(bytes, 0x4a43).and_then(Font::half_points),
        ..Default::default()
    }
}
fn add_bullet(chars: &mut Vec<u16>, fmt: &mut Format, start: usize, sprms: &[u8]) -> Res<()> {
    if property(sprms, 0x460b).unwrap_or(0) != 0 {
        if chars.len() > 65534 {
            return Err(LARGE.into());
        }
        chars.splice(start..start, ['•' as u16, ' ' as u16]);
        for run in fmt
            .runs
            .iter_mut()
            .rev()
            .take_while(|run| run.start >= start as u32)
        {
            run.start += 2;
        }
    }
    Ok(())
}
fn paragraph_kind(props: &[u8], sprms: &[u8]) -> Kind {
    let heading = property(sprms, 0x2640).map_or_else(|| word(props, 0).unwrap_or(0), |n| n + 1);
    if (1..=9).contains(&heading) {
        Kind::Heading(heading as u8)
    } else {
        Kind::Paragraph
    }
}
// A picture or manual break can split the text of one logical paragraph.
fn emit_part(
    doc: &mut Word,
    chars: &mut Vec<u16>,
    fmt: &mut Format,
    (props, sprms): (&[u8], &[u8]),
    split: &mut bool,
) -> Res<()> {
    fmt.style = paragraph(sprms);
    if !*split {
        add_bullet(chars, fmt, 0, sprms)?;
    }
    doc.formatted(
        paragraph_kind(props, sprms),
        vec![String::from_utf16_lossy(chars)],
        vec![std::mem::take(fmt)],
    )?;
    chars.clear();
    *split = true;
    Ok(())
}
fn table_widths(sprms: &[u8], formats: &mut [Format]) {
    let Some(data) = operand(sprms, 0xd608) else {
        return;
    };
    if data.get(2).copied().map(usize::from) != Some(formats.len())
        || data.len() < 5 + 2 * formats.len()
    {
        return;
    }
    for (i, f) in formats.iter_mut().enumerate() {
        let edge = |n| word(data, n).unwrap_or(0) as i16 as f64;
        f.width = (edge(5 + i * 2) - edge(3 + i * 2)).max(0.) / 15.;
    }
}
fn picture_size(d: &[u8]) -> Option<(f64, f64)> {
    let w = word(d, 28).ok()? as f64 * word(d, 32).ok()? as f64 / 15000.;
    let h = word(d, 30).ok()? as f64 * word(d, 34).ok()? as f64 / 15000.;
    (w > 0. && h > 0.).then_some((w, h))
}
#[derive(Default)]
struct PictureShape {
    id: Option<usize>,
    index: Option<usize>,
    crop: [f32; 4],
}
fn picture_shape(mut body: &[u8]) -> PictureShape {
    let mut shape = PictureShape::default();
    while let Some((count, code, props)) = record(&mut body) {
        match code {
            0xf00a => shape.id = long(props, 0).ok(),
            0xf00b | 0xf121 | 0xf122 => {
                for prop in props.chunks_exact(6).take(count) {
                    let key = word(prop, 0).unwrap_or_default();
                    if key & 0x8000 != 0 {
                        continue;
                    }
                    let value = long(prop, 2).unwrap_or_default();
                    match key & 0x3fff {
                        0x104 => shape.index = value.checked_sub(1),
                        id => crop_property(&mut shape.crop, id, value),
                    }
                }
            }
            _ => {}
        }
    }
    shape
}

fn inline(data: &[u8], pos: usize) -> Option<(&[u8], [f32; 4])> {
    let pic = data.get(pos..)?;
    let len = long(pic, 0).ok()?;
    if len > 16 * 1024 * 1024 || word(pic, 4).ok()? != 68 {
        return None;
    }
    let mut records = pic.get(68..len)?;
    if word(pic, 6).ok()? == 0x66 {
        records = records.get(1 + *records.first()? as usize..)?
    }
    let image = blip(records)?;
    let crop = match record(&mut records) {
        Some((_, 0xf004, body)) => picture_shape(body).crop,
        _ => [0.; 4],
    };
    Some((image, crop))
}
// A floating image is addressed by CP -> Spa -> shape id -> 1-based
// picture index. Only embedded raster data in this file is accepted.
#[derive(Default)]
struct Drawings<'a> {
    refs: HashMap<usize, (usize, [f32; 4])>,
    store: Vec<Option<&'a [u8]>>,
    cache: HashMap<usize, Option<usize>>,
}
impl<'a> Drawings<'a> {
    fn read(data: &'a [u8], mut bytes: &'a [u8]) -> Option<Self> {
        let mut drawings = Self {
            store: picture_store(data, &mut bytes)?,
            ..Default::default()
        };
        let (0, mut main) = bytes.split_first()? else {
            return None;
        };
        let (_, 0xf002, shapes) = record(&mut main)? else {
            return None;
        };
        drawings.shapes(shapes, 0)?;
        Some(drawings)
    }
    fn shapes(&mut self, mut bytes: &[u8], depth: u8) -> Option<()> {
        if depth > 32 {
            return None;
        }
        while let Some((_, tag, body)) = record(&mut bytes) {
            if tag == 0xf003 {
                self.shapes(body, depth + 1)?
            }
            if tag != 0xf004 {
                continue;
            }
            let shape = picture_shape(body);
            if let (Some(id), Some(index)) = (shape.id, shape.index) {
                if self.refs.len() >= 25000 {
                    return None;
                }
                self.refs.insert(id, (index, shape.crop));
            }
        }
        Some(())
    }
    fn image(&mut self, doc: &mut Word, plc: &[u8], cp: usize) -> Option<(usize, Format)> {
        let n = plc.len().checked_sub(4)? / 30;
        let i = interval(plc, n, cp)?;
        if long(plc, i * 4).ok()? != cp {
            return None;
        }
        let spa = plc.get((n + 1) * 4 + i * 26..)?;
        let (index, crop) = *self.refs.get(&long(spa, 0).ok()?)?;
        let bytes = (*self.store.get(index)?)?;
        let flags = word(spa, 20).ok()?;
        let coord = |off| Some(long(spa, off).ok()? as i32 as f64 / 15.);
        let x = coord(4)?;
        let (w, h) = (coord(12)? - x, coord(16)? - coord(8)?);
        let id = (*self
            .cache
            .entry(index)
            .or_insert_with(|| doc.pictures.add(bytes)))?;
        let anchor = Anchor {
            square: matches!((flags >> 5) & 15, 0 | 2 | 4 | 5),
            text_side: match (flags >> 9) & 15 {
                1 => Some(Align::Left),
                2 => Some(Align::Right),
                _ => None,
            },
            from_page: (flags >> 1) & 3 == 1,
            offset: Some(x),
            left: 8.,
            right: 8.,
            ..Default::default()
        };
        Some((
            id,
            Format {
                anchor: Some(Box::new(anchor)),
                crop,
                image: (w > 0. && h > 0.).then_some((w, h)),
                ..Default::default()
            },
        ))
    }
}
pub(crate) fn parse(
    data: &[u8],
    table: &[u8],
    load_data: impl FnOnce() -> Option<Vec<u8>>,
) -> Res<Word> {
    let count = long(data, 76)?;
    if count > MAX_TEXT {
        return Err(LARGE.into());
    }
    let mut doc = Word::default();
    let mut sections = sections(data, table)?.into_iter();
    let (mut section_end, page) = sections.next().unwrap_or_default();
    doc.page = page;
    let spa = part(data, table, 40).unwrap_or_default();
    let mut drawings = None;
    let mut picture_emitted = false;
    let mut split = false;
    doc.omitted = (80..=104)
        .step_by(4)
        .any(|i| long(data, i).is_ok_and(|n| n != 0));
    let plc = pieces(part(data, table, 33)?)?;
    let n = (plc.len() - 4) / 12;
    let pap = part(data, table, 13).unwrap_or_default();
    let chp = part(data, table, 12).unwrap_or_default();
    let mut chars = Vec::<u16>::new();
    let mut row = Vec::new();
    let mut formats = Vec::new();
    let mut fmt = Format::default();
    let mut cell_paragraph = None;
    let mut fields = Vec::new();
    let mut field_code = Vec::new();
    // Large paragraph records and inline pictures share the optional Data stream.
    let stream = std::cell::LazyCell::new(load_data);
    let mut expanded = 0;
    let mut para_props = |fc, omitted: &mut bool| -> Res<_> {
        let raw = props(data, pap, fc, true, &mut 0).unwrap_or_default();
        let sprms = raw.get(2..).unwrap_or_default();
        if !matches!(word(sprms, 0).ok(), Some(0x6645 | 0x6646)) {
            return Ok((raw, sprms));
        }
        // sprmPHugePapx must be first and replaces the remainder with a PrcData.
        let record = long(sprms, 2)
            .ok()
            .and_then(|pos| stream.as_deref()?.get(pos..))
            .and_then(|d| {
                let len = word(d, 0).ok()?;
                if !(10..=0x3fa2).contains(&len) {
                    return None;
                }
                d.get(2..2 + len)
            });
        let Some(record) = record else {
            *omitted = true;
            return Ok((&[][..], &[][..]));
        };
        expanded += record.len();
        if expanded > 8 * MAX_TEXT {
            return Err(LARGE.into());
        }
        Ok((raw, record))
    };
    let mut cache = HashMap::new();
    let piece = |i: usize, cp: usize| -> Res<_> {
        let next = long(plc, 4 * (i + 1))?.min(count);
        if next <= cp {
            return Err(BAD.into());
        }
        let raw = long(plc, 4 * (n + 1) + 8 * i + 2)?;
        let compressed = raw & 0x40000000 != 0;
        let step = if compressed { 1 } else { 2 };
        let start = (raw & 0x3fffffff) * step / 2;
        let bytes = data.get(start..start + (next - cp) * step).ok_or(BAD)?;
        Ok((next, start, step, bytes))
    };
    // Count inline and floating picture markers before allocating the pixel budget.
    let mut cp = 0;
    for i in 0..n {
        if cp >= count || doc.pictures.expected >= 256 {
            break;
        }
        let (next, _, step, bytes) = piece(i, cp)?;
        let markers = bytes
            .chunks_exact(step)
            .filter(|u| matches!(u[0], 1 | 8) && (step == 1 || u[1] == 0));
        doc.pictures.expected += markers.take(256 - doc.pictures.expected).count();
        cp = next;
    }
    cp = 0;
    for i in 0..n {
        if cp >= count {
            break;
        }
        let (next, start, step, bytes) = piece(i, cp)?;
        let mut end = 0;
        let mut current = Font::default();
        let mut hidden = false;
        let mut symbol = false;
        for (j, unit) in bytes.chunks_exact(step).enumerate() {
            let fc = start + j * step;
            let c = if step == 1 {
                expand(unit[0])
            } else {
                u16::from_le_bytes([unit[0], unit[1]])
            };
            if fc >= end && !chp.is_empty() {
                let chpx = props(data, chp, fc, false, &mut end).unwrap_or_default();
                current = font(chpx);
                symbol = property(chpx, 0x6a09).is_some();
                hidden = property(chpx, 0x0800) == Some(1) // sprmCFRMarkDel
                    || property(chpx, 0x083c) == Some(1); // sprmCFVanish
            }
            // Omit deleted and hidden runs before assigning offsets. Keep field,
            // paragraph, section and table delimiters for the document parser.
            if hidden && !matches!(c, 7 | 12 | 13 | 19..=21) {
                continue;
            }
            let start_unit = chars.len();
            // A manual break can split a paragraph into several text and picture rows.
            let first_part = !split && !picture_emitted && cell_paragraph.is_none();
            match c {
                19 => {
                    if fields.len() >= 64 {
                        return Err(LARGE.into());
                    }
                    if fields.is_empty() {
                        field_code.clear();
                    }
                    fields.push(false)
                }
                20 => {
                    if let Some(show) = fields.last_mut() {
                        *show = true
                    }
                }
                21 => {
                    if fields.pop() == Some(false) && fields.is_empty() {
                        let code = String::from_utf16_lossy(&field_code);
                        if let Some(text) = crate::word::equation_base(&code, &mut doc.omitted) {
                            chars.extend(text.encode_utf16());
                        }
                    }
                }
                _ if fields.contains(&false) => {
                    if fields.len() == 1 && field_code.len() < 4096 {
                        field_code.push(c);
                    }
                }
                7 | 13 => {
                    let (props, sprms) = para_props(fc, &mut doc.omitted)?;
                    if cell_paragraph.is_none() {
                        fmt.style = paragraph(sprms);
                        fmt.new_page |= first_part && property(sprms, 0x2407) == Some(1);
                    }
                    let start = cell_paragraph.take().unwrap_or(0);
                    let row_end = c == 7 && property(sprms, 0x2417) == Some(1);
                    let continuation = std::mem::take(&mut split);
                    if !row_end && !continuation && (!picture_emitted || chars.len() > start) {
                        add_bullet(&mut chars, &mut fmt, start, sprms)?;
                    }
                    // A paragraph mark inside a cell is not the end of its row.
                    // Keep the same UTF-16 buffer so the next run starts after the break.
                    if c == 13 && property(sprms, 0x2416) == Some(1) {
                        if chars.len() >= 65536 {
                            return Err(LARGE.into());
                        }
                        chars.push(10);
                        cell_paragraph = Some(chars.len());
                        continue;
                    }
                    let text = String::from_utf16_lossy(&chars);
                    chars.clear();
                    if c == 7 {
                        if row_end || (props.is_empty() && text.is_empty() && !row.is_empty()) {
                            if !text.is_empty() {
                                row.push(text);
                                formats.push(std::mem::take(&mut fmt));
                            }
                            table_widths(sprms, &mut formats);
                            doc.formatted(
                                Kind::Table,
                                std::mem::take(&mut row),
                                std::mem::take(&mut formats),
                            )?;
                            fmt = Format::default();
                        } else {
                            if row.len() >= 128 {
                                return Err(LARGE.into());
                            }
                            row.push(text);
                            formats.push(std::mem::take(&mut fmt));
                        }
                    } else {
                        if !row.is_empty() {
                            doc.formatted(
                                Kind::Table,
                                std::mem::take(&mut row),
                                std::mem::take(&mut formats),
                            )?
                        }
                        let kind = paragraph_kind(props, sprms);
                        if !picture_emitted || !text.is_empty() {
                            doc.formatted(kind, vec![text], vec![std::mem::take(&mut fmt)])?;
                        } else {
                            fmt = Format::default();
                        }
                    }
                    picture_emitted = false;
                }
                8 => {
                    let drawings = drawings.get_or_insert_with(|| {
                        Drawings::read(data, part(data, table, 50).unwrap_or_default())
                            .unwrap_or_default()
                    });
                    if let Some((id, mut picture)) = drawings.image(&mut doc, spa, cp + j) {
                        let (_, sprms) = para_props(fc, &mut doc.omitted)?;
                        picture.table_attachment = !formats.is_empty()
                            || cell_paragraph.is_some()
                            || property(sprms, 0x2416) == Some(1);
                        if let Some(first) = formats.first_mut() {
                            picture.take_break_from(first);
                        } else if first_part {
                            fmt.new_page |= property(sprms, 0x2407) == Some(1);
                        }
                        picture.take_break_from(&mut fmt);
                        doc.formatted(Kind::Image(id), vec!["[画像]".into()], vec![picture])?;
                        picture_emitted = true;
                    } else {
                        doc.omitted = true;
                        chars.extend("[画像・図形（未表示）]".encode_utf16());
                    }
                }
                1 => {
                    let location =
                        props(data, chp, fc, false, &mut 0).and_then(|s| property(s, 0x6a03));
                    let image = location.and_then(|pos| {
                        if cache.len() >= 256 {
                            return None;
                        }
                        *cache.entry(pos).or_insert_with(|| {
                            let (bytes, crop) = inline(stream.as_deref()?, pos)?;
                            Some((doc.pictures.add(bytes)?, crop))
                        })
                    });
                    if let Some((i, crop)) = image {
                        let (props, sprms) = para_props(fc, &mut doc.omitted)?;
                        if let Some(first) = formats.first_mut() {
                            fmt.take_break_from(first);
                        } else if first_part {
                            fmt.new_page |= property(sprms, 0x2407) == Some(1);
                        }
                        if !chars.is_empty()
                            && cell_paragraph.is_none()
                            && property(sprms, 0x2416) != Some(1)
                        {
                            emit_part(&mut doc, &mut chars, &mut fmt, (props, sprms), &mut split)?;
                        }
                        let image =
                            location.and_then(|pos| picture_size(stream.as_deref()?.get(pos..)?));
                        let style = paragraph(sprms);
                        doc.formatted(
                            Kind::Image(i),
                            vec!["[画像]".into()],
                            vec![Format {
                                image,
                                style,
                                crop,
                                table_attachment: !formats.is_empty()
                                    || cell_paragraph.is_some()
                                    || property(sprms, 0x2416) == Some(1),
                                new_page: std::mem::take(&mut fmt.new_page),
                                new_column: std::mem::take(&mut fmt.new_column),
                                ..Default::default()
                            }],
                        )?;
                        picture_emitted = true;
                    } else {
                        doc.omitted = true;
                        chars.extend("[画像・図形（未表示）]".encode_utf16())
                    }
                }
                9 => chars.push(9),
                12 | 14 => {
                    let parts = para_props(fc, &mut doc.omitted)?;
                    if cell_paragraph.is_some() || property(parts.1, 0x2416) == Some(1) {
                        if chars.len() >= 65536 {
                            return Err(LARGE.into());
                        }
                        chars.push(10);
                        continue;
                    }
                    if !chars.is_empty() {
                        if first_part {
                            fmt.new_page |= property(parts.1, 0x2407) == Some(1);
                        }
                        emit_part(&mut doc, &mut chars, &mut fmt, parts, &mut split)?;
                    }
                    split |= picture_emitted;
                    picture_emitted = false;
                    if c == 12
                        && cp + j + 1 == section_end
                        && let Some((end, page)) = sections.next()
                    {
                        split = false;
                        doc.sections.push((doc.rows.len(), doc.page));
                        section_end = end;
                        doc.page = page;
                    } else {
                        fmt.new_page = c == 12;
                        fmt.new_column = c == 14;
                    }
                }
                11 => chars.push(10),
                30 => chars.push(0x2011),
                31 => {}
                0..=31 => doc.omitted = true,
                0x28 if symbol => {
                    doc.omitted = true;
                    chars.push(0xfffd);
                }
                _ => chars.push(c),
            }
            if chars.len() > start_unit && !chp.is_empty() && current != Font::default() {
                let len = (chars.len() - start_unit) as u32;
                if let Some(last) = fmt.runs.last_mut()
                    && last.font == current
                    && last.start + last.len == start_unit as u32
                {
                    last.len += len
                } else {
                    fmt.runs.push(Run {
                        start: start_unit as u32,
                        len,
                        font: current.clone(),
                    })
                }
            }
            if chars.len() > 65536 {
                return Err(LARGE.into());
            }
        }
        cp = next;
    }
    if cp != count {
        return Err(BAD.into());
    }
    if !row.is_empty() {
        doc.formatted(Kind::Table, row, formats)?
    }
    if !chars.is_empty() {
        doc.formatted(
            Kind::Paragraph,
            vec![String::from_utf16_lossy(&chars)],
            vec![fmt],
        )?
    }
    Ok(doc)
}
