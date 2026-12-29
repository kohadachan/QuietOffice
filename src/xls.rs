use crate::xlsx::{
    Cell, INDEXED, LIMIT, Shape, Sheet, Style, builtin, display_cell, rgb, validate_merges,
};
use crate::{
    LARGE, MIB,
    cfb::{LOCKED, bytes, long, word},
};
use std::collections::HashMap;
type Res<T> = Result<T, String>;
const BAD: &str = "xls ファイルの構造が不正か、途中で切れています";
pub(crate) const OLD: &str = "Excel 95 以前の形式（BIFF5 以前）には対応していません";
const CONT: usize = 0x3c;
fn record<'a>(input: &mut &'a [u8]) -> Res<(usize, &'a [u8])> {
    let id = word(input, 0)?;
    let end = 4 + word(input, 2)?;
    let d = input.get(4..end).ok_or(BAD)?;
    *input = &input[end..];
    Ok((id, d))
}
fn next<'a>(input: &mut &'a [u8]) -> Res<(usize, &'a [u8])> {
    let mut depth = 0;
    loop {
        let (id, d) = record(input)?;
        match id {
            0x2f => return Err(LOCKED.into()),
            0x809 => depth += 1,
            0xa if depth > 0 => depth -= 1,
            _ if depth == 0 => return Ok((id, d)),
            _ => {}
        }
    }
}

// Only a continuation inside character data starts with a new encoding byte.
struct Strings<'a, 'b> {
    part: &'a [u8],
    input: &'b mut &'a [u8],
}
impl Strings<'_, '_> {
    fn more(&mut self) -> Res<()> {
        if word(self.input, 0)? != CONT {
            return Err(BAD.into());
        }
        self.part = record(self.input)?.1;
        Ok(())
    }
    fn take<const N: usize>(&mut self) -> Res<[u8; N]> {
        let mut b = [0; N];
        for v in &mut b {
            while self.part.is_empty() {
                self.more()?
            }
            *v = self.part[0];
            self.part = &self.part[1..];
        }
        Ok(b)
    }
    fn chars(&mut self, n: usize, mut wide: bool) -> Res<String> {
        let mut units = Vec::new();
        for _ in 0..n {
            while self.part.is_empty() {
                self.more()?;
                wide = bytes::<1>(self.part, 0)?[0] & 1 != 0;
                self.part = &self.part[1..];
            }
            units.push(if wide {
                let v = word(self.part, 0)?;
                self.part = &self.part[2..];
                v as u16
            } else {
                self.take::<1>()?[0] as u16
            });
        }
        Ok(String::from_utf16_lossy(&units))
    }
    fn string(&mut self) -> Res<String> {
        let n = u16::from_le_bytes(self.take()?) as usize;
        let flags = self.take::<1>()?[0];
        let runs = if flags & 8 != 0 {
            u16::from_le_bytes(self.take()?) as usize
        } else {
            0
        };
        let ext = if flags & 4 != 0 {
            u32::from_le_bytes(self.take()?) as usize
        } else {
            0
        };
        let text = self.chars(n, flags & 1 != 0)?;
        self.skip(runs * 4 + ext)?;
        Ok(text)
    }
    fn skip(&mut self, mut skip: usize) -> Res<()> {
        while skip > self.part.len() {
            skip -= self.part.len();
            self.more()?;
        }
        self.part = &self.part[skip..];
        Ok(())
    }
}

#[derive(Default)]
struct Book {
    shared: Vec<String>,
    formats: HashMap<usize, String>,
    indexed: Option<[u32; 64]>,
    styles: Vec<Style>,
    mac: bool,
    cells: usize,
    dimensions: usize,
    bytes: usize,
    shapes: usize,
}
fn charge(total: &mut usize, n: usize, max: usize) -> Res<()> {
    if n > max - *total {
        return Err(LARGE.into());
    }
    *total += n;
    Ok(())
}
const TEXT_LIMIT: usize = 256 * MIB as usize;
fn bof(input: &mut &[u8]) -> Res<usize> {
    let (id, d) = record(input)?;
    if matches!(id, 9 | 0x209 | 0x409) || (id == 0x809 && word(d, 0)? < 0x600) {
        return Err(OLD.into());
    }
    if id != 0x809 || word(d, 0)? != 0x600 {
        return Err(BAD.into());
    }
    word(d, 2)
}
pub(crate) fn workbook(data: &[u8]) -> Res<Vec<Sheet>> {
    let mut input = data;
    if bof(&mut input)? != 5 {
        return Err(BAD.into());
    }
    let mut b = Book::default();
    let mut sheets = Vec::new();
    let mut positions = Vec::new();
    let mut fonts = Vec::new();
    let mut xfs = Vec::new();
    let mut colors = INDEXED;
    loop {
        let (id, d) = next(&mut input)?;
        match id {
            0xa => break,
            0x85 => {
                if sheets.len() >= 1024 {
                    return Err(LARGE.into());
                }
                let name = Strings {
                    part: d.get(8..).ok_or(BAD)?,
                    input: &mut input,
                }
                .chars(d[6] as usize, d[7] & 1 != 0)?;
                positions.push((long(d, 0)?, sheets.len(), d[5]));
                sheets.push(Sheet {
                    name,
                    hidden: d[4] & 3 != 0,
                    height: 15.,
                    width: 64. / 7., // 8.43 characters plus padding
                    size: (1, 1),
                    ..Default::default()
                });
            }
            0x22 => b.mac = word(d, 0)? != 0,
            0xfc => {
                let count = long(d, 4)?;
                if count > LIMIT - b.shared.len() {
                    return Err(LARGE.into());
                }
                let mut strings = Strings {
                    part: &d[8..],
                    input: &mut input,
                };
                for _ in 0..count {
                    let text = strings.string()?;
                    charge(&mut b.bytes, text.len(), TEXT_LIMIT)?;
                    b.shared.push(text);
                }
            }
            0x31 => {
                if fonts.len() >= 65536 {
                    return Err(LARGE.into());
                }
                if fonts.len() == 4 {
                    fonts.push((false, 0x7fff))
                }
                fonts.push((word(d, 6)? >= 700 || word(d, 2)? & 1 != 0, word(d, 4)?));
            }
            0x41e => {
                let index = word(d, 0)?;
                let fmt = Strings {
                    part: &d[2..],
                    input: &mut input,
                }
                .string()?;
                if fmt.len() > 1024 {
                    return Err(LARGE.into());
                }
                b.formats.insert(index, fmt);
            }
            0xe0 => {
                if xfs.len() >= 65536 {
                    return Err(LARGE.into());
                }
                xfs.push(bytes::<20>(d, 0)?);
            }
            0x92 => {
                let n = word(d, 0)?;
                if n > 56 {
                    return Err(BAD.into());
                }
                for i in 0..n {
                    let [r, g, blue, _] = bytes(d, 2 + i * 4)?;
                    colors[8 + i] = rgb(&format!("{r:02x}{g:02x}{blue:02x}")).ok_or(BAD)?;
                }
            }
            _ => {}
        }
    }
    for xf in xfs {
        let (bold, fg) = fonts.get(word(&xf, 0)?).copied().unwrap_or((false, 0x7fff));
        let fill = word(&xf, 18)?;
        let pattern = colors.get(fill & 127).copied();
        b.styles.push(Style {
            bold,
            fg: colors.get(fg).copied(),
            bg: match xf[17] >> 2 {
                0 => None,
                1 => pattern,
                kind => {
                    let coverage = match kind {
                        3 => 12,
                        4 | 11..=16 => 4,
                        17 => 2,
                        18 => 1,
                        _ => 8,
                    };
                    Some(crate::xlsx::hatch(
                        pattern,
                        colors.get((fill >> 7) & 127).copied(),
                        coverage,
                    ))
                }
            },
            align: match xf[6] & 7 {
                1 => -1,
                2 | 6 => 1,
                3 => 2,
                _ => 0,
            },
            wrap: xf[6] & 8 != 0,
            format: word(&xf, 2)?,
            copy_minus: false,
        });
    }
    b.indexed = Some(colors);
    if positions.is_empty() {
        return Err(BAD.into());
    }
    // Bound every substream by its physical successor, preserving tab order.
    positions.sort_unstable();
    let mut end = data.len();
    for (start, i, kind) in positions.into_iter().rev() {
        if start < data.len() - input.len() {
            return Err(BAD.into());
        }
        let mut part = data.get(start..end).ok_or(BAD)?;
        end = start;
        if kind == 0 && bof(&mut part)? == 0x10 {
            b.sheet(part, &mut sheets[i])?
        } else {
            sheets[i].drawings = true
        }
    }
    Ok(sheets)
}

fn rk(v: usize) -> f64 {
    let n = if v & 2 != 0 {
        ((v as i32) >> 2) as f64
    } else {
        f64::from_bits(((v & !3) as u64) << 32)
    };
    if v & 1 != 0 { n / 100. } else { n }
}
fn boolean(v: u8, error: bool) -> &'static str {
    if !error {
        return if v == 0 { "FALSE" } else { "TRUE" };
    }
    match v {
        0 => "#NULL!",
        7 => "#DIV/0!",
        15 => "#VALUE!",
        23 => "#REF!",
        29 => "#NAME?",
        36 => "#NUM!",
        42 => "#N/A",
        43 => "#GETTING_DATA",
        _ => "#ERROR!",
    }
}
enum Value<'a> {
    Shared(usize),
    Num(f64),
    Text(&'a str),
    Literal(&'a str),
}
impl Book {
    fn put(&mut self, s: &mut Sheet, p: (usize, usize), xf: usize, v: Value) -> Res<()> {
        if p.1 >= 256 {
            return Err(BAD.into());
        }
        charge(&mut self.cells, 1, LIMIT)?;
        let mut style = self.styles.get(xf).copied().unwrap_or_default();
        let fmt = self
            .formats
            .get(&style.format)
            .map_or_else(|| builtin(style.format), String::as_str);
        let mut show = |s: &str, number| {
            display_cell(
                s,
                fmt,
                number,
                self.mac,
                &mut style,
                self.indexed.as_ref().unwrap_or(&INDEXED),
            )
        };
        let text = match v {
            Value::Shared(index) => show(self.shared.get(index).ok_or(BAD)?, false),
            Value::Num(n) if n.is_finite() => show(&n.to_string(), true),
            Value::Num(_) => return Err(BAD.into()),
            Value::Text(t) => show(t, false),
            Value::Literal(t) => t.into(),
        };
        charge(&mut self.bytes, text.len(), TEXT_LIMIT)?;
        s.include(p);
        if s.cells
            .insert(
                p,
                Cell {
                    text,
                    numeric: matches!(v, Value::Num(_)),
                    style,
                },
            )
            .is_some()
        {
            return Err("セル番地が重複しています".into());
        }
        Ok(())
    }
    fn sheet(&mut self, mut input: &[u8], s: &mut Sheet) -> Res<()> {
        let mut drawing = Drawing::default();
        let mut pending = None;
        let mut standard = false;
        loop {
            let (id, d) = match next(&mut input) {
                Ok(r) => r,
                Err(e) if e == BAD && matches!(word(input, 0), Ok(0xec | 0x5d | 0x1b6 | CONT)) => {
                    // A truncated drawing leaves no reliable next record boundary.
                    s.drawings = true;
                    break;
                }
                Err(e) => return Err(e),
            };
            match id {
                0xa => break,
                0x207 => {
                    let (p, xf) = pending.take().ok_or(BAD)?;
                    let t = Strings {
                        part: d,
                        input: &mut input,
                    }
                    .string()?;
                    self.put(s, p, xf, Value::Text(&t))?;
                }
                0xfd | 0x204 | 0xd6 | 0x203 | 0x27e | 0x201 | 0x205 | 6 => {
                    let p = (word(d, 0)?, word(d, 2)?);
                    let xf = word(d, 4)?;
                    let text;
                    let value = match id {
                        0xfd => Value::Shared(long(d, 6)?),
                        0x204 | 0xd6 => {
                            text = Strings {
                                part: &d[6..],
                                input: &mut input,
                            }
                            .string()?;
                            Value::Text(&text)
                        }
                        0x201 => Value::Literal(""),
                        0x205 => {
                            let [v, e] = bytes(d, 6)?;
                            Value::Literal(boolean(v, e != 0))
                        }
                        0x27e => Value::Num(rk(long(d, 6)?)),
                        6 if word(d, 12)? == 0xffff => match d[6] {
                            0 => {
                                if pending.replace((p, xf)).is_some() {
                                    return Err(BAD.into());
                                }
                                continue;
                            }
                            1 | 2 => Value::Literal(boolean(d[8], d[6] == 2)),
                            3 => Value::Literal(""),
                            _ => return Err(BAD.into()),
                        },
                        _ => Value::Num(f64::from_le_bytes(bytes(d, 6)?)),
                    };
                    self.put(s, p, xf, value)?;
                }
                0xbd | 0xbe => {
                    let (row, start) = (word(d, 0)?, word(d, 2)?);
                    let end = word(d, d.len() - 2)?;
                    let step = if id == 0xbd { 6 } else { 2 };
                    if end >= 256 || start > end || d.len() != 6 + step * (end - start + 1) {
                        return Err(BAD.into());
                    }
                    for c in start..=end {
                        let i = 4 + (c - start) * step;
                        let v = if step == 6 {
                            Value::Num(rk(long(d, i + 2)?))
                        } else {
                            Value::Literal("")
                        };
                        self.put(s, (row, c), word(d, i)?, v)?;
                    }
                }
                0xe5 => {
                    let n = word(d, 0)?;
                    if n + s.merges.len() > 50000 {
                        return Err(LARGE.into());
                    }
                    charge(&mut self.dimensions, n, LIMIT)?;
                    for i in (2..2 + n * 8).step_by(8) {
                        let a = (word(d, i)?, word(d, i + 4)?);
                        let z = (word(d, i + 2)?, word(d, i + 6)?);
                        if a.0 > z.0 || a.1 > z.1 || z.1 >= 256 {
                            return Err(BAD.into());
                        }
                        if a == z {
                            continue;
                        }
                        s.include(z);
                        s.merges.push((a, z));
                    }
                }
                0x55 if !standard => s.width = word(d, 0)?.min(256) as f64 + 5. / 7.,
                0x99 => {
                    s.width = word(d, 0)? as f64 / 256.;
                    standard = true
                }
                0x7d => {
                    let (a, z) = (word(d, 0)?, word(d, 2)?);
                    if z > 256 || a > z {
                        return Err(BAD.into());
                    }
                    charge(&mut self.dimensions, z - a + 1, LIMIT)?;
                    let width = if word(d, 8)? & 1 != 0 {
                        0.
                    } else {
                        word(d, 4)? as f64 / 256.
                    };
                    for c in a..=z.min(255) {
                        s.widths.insert(c, width);
                    }
                }
                0x225 => {
                    s.height = if word(d, 0)? & 2 != 0 {
                        0.
                    } else {
                        word(d, 2)?.min(8200) as f64 / 20.
                    }
                }
                0x208 => {
                    charge(&mut self.dimensions, 1, LIMIT)?;
                    let flags = word(d, 12)?;
                    let ht = word(d, 6)?;
                    let height = if flags & 32 != 0 {
                        0.
                    } else if ht & 0x8000 != 0 {
                        s.height
                    } else {
                        ht.min(8200) as f64 / 20.
                    };
                    s.heights.insert(word(d, 0)?, height);
                }
                0xec | 0x5d | 0x1b6 => {
                    if drawing.add(id, d, &mut input).is_err() {
                        s.drawings = true
                    }
                }
                0x7f => s.drawings = true,
                _ => {}
            }
        }
        if pending.is_some() {
            return Err(BAD.into());
        }
        validate_merges(&mut s.merges)?;
        if drawing.finish(s, self).is_err() {
            s.drawings = true
        }
        Ok(())
    }
}

#[derive(Default)]
struct Object {
    kind: usize,
    state: Option<usize>,
    text: String,
}
impl Object {
    fn parse(mut d: &[u8]) -> Res<Self> {
        let (id, cmo) = record(&mut d)?;
        if id != 0x15 {
            return Err(BAD.into());
        }
        let mut obj = Self {
            kind: word(cmo, 0)?,
            ..Default::default()
        };
        if matches!(obj.kind, 11 | 12) {
            while !d.is_empty() {
                let (ft, p) = record(&mut d)?;
                match ft {
                    0 => break,
                    0x12 => obj.state = Some(word(p, 0)?),
                    0xa | 0xb if obj.state.is_none() && p.len() >= 2 => {
                        obj.state = Some(word(p, 0)?)
                    }
                    _ => {}
                }
            }
        }
        Ok(obj)
    }
}
#[derive(Default)]
struct Drawing {
    data: Vec<u8>,
    // BIFF interrupts the Escher stream at ClientData and ClientTextbox.
    objects: std::collections::BTreeMap<usize, Object>,
    text_bytes: usize,
}
impl Drawing {
    fn add<'a>(&mut self, id: usize, d: &'a [u8], input: &mut &'a [u8]) -> Res<()> {
        let offset = self.data.len();
        if self.objects.len() >= 50000 && id != 0xec && !self.objects.contains_key(&offset) {
            return Err(LARGE.into());
        }
        let mut part = match id {
            0xec => d,
            0x5d => {
                self.objects.insert(offset, Object::parse(d)?);
                &[][..]
            }
            _ => {
                let n = word(d, 10)?;
                let mut strings = Strings { part: &[], input };
                let text = strings.chars(n, false)?;
                charge(&mut self.text_bytes, text.len(), 8 * MIB as usize)?;
                self.objects.entry(offset).or_default().text = text;
                if n > 0 {
                    strings.skip(word(d, 12)?)?;
                }
                &[][..]
            }
        };
        // After OBJ or the TXO formatting runs, CONTINUE may resume Escher.
        loop {
            if self.data.len() + part.len() > 64 * MIB as usize {
                return Err(LARGE.into());
            }
            self.data.extend_from_slice(part);
            if word(input, 0).ok() != Some(CONT) {
                break;
            }
            part = record(input)?.1;
        }
        Ok(())
    }
    fn finish(mut self, s: &mut Sheet, b: &mut Book) -> Res<()> {
        if !self.data.is_empty() {
            let data = std::mem::take(&mut self.data);
            let mut grid = Grid::default();
            self.walk(&data, 0, 0, None, &mut grid, s, b)?;
        }
        if !self.objects.is_empty() {
            s.drawings = true
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &mut self,
        mut d: &[u8],
        mut off: usize,
        depth: usize,
        mut parent: Option<Group>,
        grid: &mut Grid,
        s: &mut Sheet,
        b: &mut Book,
    ) -> Res<()> {
        if depth > 32 {
            return Err(BAD.into());
        }
        while !d.is_empty() {
            let kind = word(d, 2)?;
            let length = long(d, 4)?;
            let end = (8 + length).min(d.len());
            if end != 8 + length {
                s.drawings = true
            }
            let body = &d[8..end];
            match kind {
                0xf002 | 0xf003 => {
                    if self
                        .walk(body, off + 8, depth + 1, parent, grid, s, b)
                        .is_err()
                    {
                        s.drawings = true
                    }
                }
                0xf004 => {
                    charge(&mut b.shapes, 1, 100000)?;
                    // An OBJ and its TXO can be separated by more drawing records.
                    let mut obj = Object::default();
                    while let Some((&key, _)) = self.objects.first_key_value() {
                        if key > off + end {
                            break;
                        }
                        let Some((_, part)) = self.objects.pop_first() else {
                            break;
                        };
                        if key <= off {
                            s.drawings = true;
                            continue;
                        }
                        if part.kind != 0 {
                            obj.kind = part.kind;
                            obj.state = part.state
                        }
                        if !part.text.is_empty() {
                            obj.text = part.text
                        }
                    }
                    match shape(body, obj, parent, grid, s, b) {
                        Ok(Some(group)) => parent = Some(group),
                        Ok(None) => {}
                        Err(_) => s.drawings = true,
                    }
                }
                _ => {}
            }
            d = &d[end..];
            off += end;
        }
        Ok(())
    }
}

type Bounds = [f64; 4]; // left, top, right, bottom
#[derive(Clone, Copy)]
struct Group {
    local: Bounds,
    anchor: Bounds,
    hidden: bool,
}
#[derive(Default)]
struct Grid {
    cols: Vec<f64>,
    rows: Vec<f64>,
}
impl Grid {
    fn child(&mut self, s: &Sheet, g: Group, child: Bounds) -> Res<Bounds> {
        // Interpolate in sheet distances, not cell counts (unequal row heights).
        let mut out = [0.; 4];
        for axis in 0..2 {
            let (edges, sizes, default, max) = if axis == 0 {
                (&mut self.cols, &s.widths, s.width, 256)
            } else {
                (&mut self.rows, &s.heights, s.height, 65536)
            };
            let lo = g.anchor[axis];
            let hi = g.anchor[axis + 2];
            if edges.is_empty() {
                edges.push(0.)
            }
            while edges.len() <= hi.ceil() as usize {
                let i = edges.len() - 1;
                edges.push(edges[i] + sizes.get(&i).unwrap_or(&default));
            }
            let at = |x: f64| {
                let i = x as usize;
                edges[i] + x.fract() * (edges.get(i + 1).copied().unwrap_or(edges[i]) - edges[i])
            };
            let (start, extent) = (at(lo), at(hi) - at(lo));
            let span = g.local[axis + 2] - g.local[axis];
            if span == 0. {
                return Err(BAD.into());
            }
            for i in [axis, axis + 2] {
                let t = (child[i] - g.local[axis]) / span;
                let dist = start + t * extent;
                while edges.len() <= max && edges[edges.len() - 1] < dist {
                    let k = edges.len() - 1;
                    edges.push(edges[k] + sizes.get(&k).unwrap_or(&default));
                }
                let k = edges.partition_point(|&v| v <= dist).saturating_sub(1);
                out[i] = if let Some(&next) = edges.get(k + 1) {
                    k as f64 + ((dist - edges[k]) / (next - edges[k])).clamp(0., 1.)
                } else {
                    k as f64
                };
                if !out[i].is_finite() {
                    return Err(BAD.into());
                }
            }
        }
        Ok(out)
    }
}
fn bounds(d: &[u8]) -> Res<Bounds> {
    let mut coords = [0.; 4];
    for (i, v) in coords.iter_mut().enumerate() {
        *v = if d.len() == 8 {
            word(d, 2 * i)? as i16 as f64
        } else {
            long(d, 4 * i)? as i32 as f64
        };
    }
    Ok(coords)
}
fn shape(
    mut d: &[u8],
    mut obj: Object,
    parent: Option<Group>,
    grid: &mut Grid,
    s: &mut Sheet,
    b: &mut Book,
) -> Res<Option<Group>> {
    let mut anchor = None;
    let mut local = None;
    let mut hidden = parent.is_some_and(|g| g.hidden);
    let mut patriarch = false;
    let mut textbox = false;
    while !d.is_empty() {
        let instance = word(d, 0)? >> 4;
        let kind = word(d, 2)?;
        let end = 8 + long(d, 4)?;
        let p = d.get(8..end).ok_or(BAD)?;
        d = &d[end..];
        match kind {
            0xf009 => local = Some(bounds(p)?),
            0xf00a => {
                let flags = long(p, 4)?;
                patriarch = flags & 4 != 0;
                hidden |= flags & 8 != 0;
                textbox = instance == 202;
            }
            0xf00b | 0xf121 | 0xf122 => {
                for j in (0..instance * 6).step_by(6) {
                    if word(p, j)? & 0x3fff == 0x3bf {
                        hidden |= long(p, j + 2)? & 0x20002 == 0x20002
                    }
                }
            }
            0xf010 => {
                let mut a = [0.; 4];
                for (i, v) in a.iter_mut().enumerate() {
                    let j = 2 + 4 * i;
                    let unit = if i % 2 == 0 { 1024. } else { 256. };
                    *v = word(p, j)? as f64 + word(p, j + 2)? as f64 / unit;
                    if *v > if i % 2 == 0 { 256. } else { 65536. } {
                        return Err(BAD.into());
                    }
                }
                anchor = Some(a);
            }
            0xf00f => anchor = Some(grid.child(s, parent.ok_or(BAD)?, bounds(p)?)?),
            _ => {}
        }
    }
    if patriarch || (local.is_some() && anchor.is_none() && parent.is_none()) {
        return Ok(None);
    }
    if hidden && local.is_none() {
        return Ok(None);
    }
    let mut a = anchor.ok_or(BAD)?;
    if a[0] > a[2] {
        a.swap(0, 2)
    }
    if a[1] > a[3] {
        a.swap(1, 3)
    }
    let group = local.map(|local| Group {
        local,
        anchor: a,
        hidden,
    });
    if hidden {
        return Ok(group);
    }
    if matches!(obj.kind, 11 | 12) {
        let mark = match (obj.kind, obj.state) {
            (11, Some(1)) => "☑",
            (11, Some(0)) => "☐",
            (12, Some(1)) => "◉",
            (12, Some(0)) => "○",
            _ => "▣",
        };
        if !obj.text.is_empty() {
            obj.text.insert(0, ' ')
        }
        obj.text.insert_str(0, mark);
    }
    if obj.text.is_empty() {
        if group.is_none() {
            s.drawings = true
        }
    } else {
        charge(&mut b.bytes, obj.text.len(), TEXT_LIMIT)?;
        s.include((a[3] as usize, a[2] as usize));
        s.shapes.push(Shape {
            start: (a[1], a[0]),
            end: (a[3], a[2]),
            text: obj.text,
            boxed: obj.kind == 6 || (textbox && !matches!(obj.kind, 7 | 11 | 12 | 14 | 19)),
        });
    }
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cfb::{
        END,
        fixture::{cfb, l, set, w, words},
    };
    use std::io::Cursor;
    fn rec(id: usize, d: &[u8]) -> Vec<u8> {
        [&w(id)[..], &w(d.len()), d].concat()
    }
    fn stream(globals: &[u8], sheet: &[u8]) -> Vec<u8> {
        let mut b = rec(0x809, &words(&[0x600, 5]));
        b.extend(globals);
        let offset = b.len() + 4 + 9 + 4;
        b.extend(rec(0x85, &[&l(offset)[..], &[0, 0, 1, 0, b'A']].concat()));
        b.extend(rec(10, &[]));
        b.extend(rec(0x809, &words(&[0x600, 16])));
        b.extend(sheet);
        b.extend(rec(10, &[]));
        b
    }
    fn parse(d: &[u8]) -> Res<Vec<Sheet>> {
        crate::xlsx::parse(Cursor::new(d))
    }
    #[test]
    fn streams_and_cycles() {
        let data = stream(&[], &rec(0x204, &[0, 0, 0, 0, 0, 0, 3, 0, 0, 65, 66, 67]));
        for size in [512, 4096] {
            for mini in [false, true] {
                let mut file = cfb(&data, mini, size, "Workbook");
                if size == 512 && mini {
                    file = crate::tests::fixture("book.xls", file);
                }
                assert_eq!(parse(&file).unwrap()[0].text((0, 0)), "ABC");
                assert!(parse(&file[..file.len() - 1]).is_err());
                let mut padded = file.clone();
                padded.extend([0; 13]);
                assert_eq!(parse(&padded).unwrap()[0].text((0, 0)), "ABC");
                if mini {
                    set(&mut file, 3 * size, 0)
                } else {
                    set(&mut file, size + 8, 2)
                }
                assert!(parse(&file).is_err());
            }
        }
        let mut file = cfb(&data, false, 512, "Workbook");
        set(&mut file, 68, 10);
        set(&mut file, 72, 2);
        file.extend([255; 512]);
        set(&mut file, 12 * 512 - 4, 10);
        assert!(parse(&file).is_err());
        set(&mut file, 68, 123456);
        assert!(parse(&file).is_err());
    }
    #[test]
    fn extended_difat_and_out_of_range_sector() {
        let mut file = cfb(&stream(&[], &[]), false, 512, "Workbook");
        // 109 FAT pointers in the header, one more in sector 10.
        file.resize(121 * 512, 255);
        set(&mut file, 44, 110);
        set(&mut file, 68, 10);
        set(&mut file, 72, 1);
        for i in 1..109 {
            set(&mut file, 76 + 4 * i, 10 + i)
        }
        set(&mut file, 11 * 512, 119);
        set(&mut file, 12 * 512 - 4, END);
        assert_eq!(parse(&file).unwrap()[0].name, "A");
        set(&mut file, 11 * 512, 120);
        assert!(parse(&file).is_err());
    }
    #[test]
    fn unsupported_and_truncated() {
        let mut data = stream(&[], &[]);
        for (name, msg) in [("EncryptedPackage", LOCKED), ("Book", OLD)] {
            assert_eq!(parse(&cfb(&data, true, 512, name)).err().unwrap(), msg)
        }
        assert_eq!(
            workbook(&stream(&rec(0x2f, &[]), &[])).err().unwrap(),
            LOCKED
        );
        data[5] = 5;
        assert_eq!(workbook(&data).err().unwrap(), OLD);
        for input in [&b"<html>test"[..], b"one,two,three"] {
            assert!(parse(input).err().unwrap().contains("CSV"))
        }
        let b = stream(&[], &rec(0xbd, &words(&[2, 3, 0, 10, 0, 3])));
        for i in 0..b.len() {
            assert!(workbook(&b[..i]).is_err())
        }
        for id in [0x203, 0x205, 0xbd, 0xbe, 6, 0xe5, 0x208, 0x7d] {
            assert!(workbook(&stream(&[], &rec(id, &[0]))).is_err())
        }
        assert!(workbook(&stream(&rec(0xfc, &[255; 8]), &[])).is_err());
    }
    #[test]
    fn split_strings_cached_formula_and_nested_chart() {
        let mut sst = vec![2, 0, 0, 0, 2, 0, 0, 0, 3, 0, 12, 1, 0, 3, 0, 0, 0, 65];
        let mut g = rec(0xfc, &sst);
        sst = vec![1, 0xe5, 0x65, 0x2c, 0x67, 0, 0];
        g.extend(rec(CONT, &sst));
        g.extend(rec(CONT, &[0, 0, 1, 2, 3, 1, 0, 0, 66]));
        let mut d = rec(0xfd, &words(&[0, 0, 0, 0, 0]));
        d.extend(rec(0xfd, &words(&[0, 1, 0, 1, 0])));
        d.extend(rec(0x809, &words(&[0x600, 32])));
        d.extend(rec(0x203, &[]));
        d.extend(rec(10, &[]));
        d.extend(rec(6, &words(&[1, 2, 0, 0, 0, 0, 65535, 0, 0, 0, 0])));
        d.extend(rec(0x207, &[2, 0, 1, 0xe5, 0x65]));
        d.extend(rec(CONT, &[0, 88]));
        d.extend(rec(0x205, &[2, 0, 1, 0, 0, 0, 7, 1]));
        let s = &workbook(&stream(&g, &d)).unwrap()[0];
        assert_eq!(s.text((0, 0)), "A日本");
        assert_eq!(s.text((0, 1)), "B");
        assert_eq!(s.text((1, 2)), "日X");
        assert_eq!(s.text((2, 1)), "#DIV/0!");
    }

    #[test]
    fn biff_negative_section_uses_red_only_for_negative_values() {
        let mut b = Book::default();
        b.styles.push(Style {
            format: 165,
            ..Default::default()
        });
        b.styles.push(Style {
            format: 38,
            ..Default::default()
        });
        b.formats.insert(165, "#,##0;[Red]#,##0".into());
        let mut s = Sheet::default();
        b.put(&mut s, (0, 0), 0, Value::Num(-1234.)).unwrap();
        b.put(&mut s, (0, 1), 0, Value::Num(1234.)).unwrap();
        b.put(&mut s, (0, 2), 1, Value::Num(-1234.)).unwrap();
        assert_eq!(s.text((0, 0)), "1,234");
        assert_eq!(s.text((0, 1)), "1,234");
        assert_eq!(s.cells[&(0, 0)].style.fg, Some(0xff0000));
        assert_eq!(s.cells[&(0, 1)].style.fg, None);
        assert_eq!(s.cells[&(0, 2)].style.fg, Some(0xff0000));
        assert_eq!(s.plain((0, 0)), "-1,234");
        assert_eq!(s.plain((0, 1)), "1,234");
    }

    #[test]
    fn japanese_builtin_dates() {
        let mut globals = Vec::new();
        let mut data = Vec::new();
        for i in 0..4 {
            globals.extend(rec(0xe0, &words(&[0, 55 + i, 0, 0, 0, 0, 0, 0, 0, 0])));
            data.extend(rec(
                0x203,
                &[&words(&[0, i, i])[..], &43586f64.to_le_bytes()].concat(),
            ));
        }
        let sheets = workbook(&stream(&globals, &data)).unwrap();
        for (i, t) in ["2019年5月", "5月1日", "R1.5.1", "令和1年5月1日"]
            .iter()
            .enumerate()
        {
            assert_eq!(sheets[0].text((0, i)), *t);
        }
    }

    #[test]
    fn biff_hatch_uses_both_palette_indices_and_automatic_paper() {
        for (kind, paper, bg) in [
            (3, 65, 0x3f3f9f),
            (2, 0, 0x000040),
            (2, 9, 0x7f7fbf),
            (4, 65, 0xbfbfdf),
            (17, 65, 0xdfdfef),
            (18, 65, 0xefeff7),
        ] {
            let mut g = rec(0x31, &words(&[240, 0, 9, 700]));
            g.extend(rec(
                0xe0,
                &words(&[0, 0, 0, 0, 0, 0, 0, 0, kind << 10, 18 | (paper << 7)]),
            ));
            let d = rec(0x27e, &words(&[0, 0, 0, 6, 0]));
            let sheet = &workbook(&stream(&g, &d)).unwrap()[0];
            let style = sheet.cells[&(0, 0)].style;
            assert_eq!((style.fg, style.bg), (Some(0xffffff), Some(bg)));
        }
    }
    #[test]
    fn numbers_styles_and_dimensions() {
        assert_eq!(rk((-10i32 as u32 | 2) as usize), -3.);
        assert_eq!(rk(503), 1.25);
        let float = (12.5f64.to_bits() >> 32) as usize;
        assert_eq!(rk(float), 12.5);
        assert_eq!(rk(float | 1), 0.125);
        let mut g = rec(0x31, &[0; 8]).repeat(4);
        g.extend(rec(0x31, &words(&[240, 0, 8, 700])));
        g.extend(rec(0x41e, &[164, 0, 4, 0, 0, 48, 46, 48, 48]));
        g.extend(rec(0xe0, &words(&[5, 164, 0, 10, 0, 0, 0, 0, 1024, 9])));
        g.extend(rec(0x92, &[2, 0, 1, 2, 3, 0, 4, 5, 6, 0]));
        let mut d = rec(0xbd, &words(&[0, 1, 0, 503, 0, 0, 10, 0, 2]));
        d.extend(rec(0xbe, &words(&[1, 0, 0, 0, 1])));
        d.extend(rec(0xe5, &words(&[1, 1, 2, 0, 1])));
        d.extend(rec(0x208, &words(&[3, 0, 0, 400, 0, 0, 32, 0])));
        d.extend(rec(0x7d, &words(&[2, 3, 1280, 0, 0, 0])));
        let s = &workbook(&stream(&g, &d)).unwrap()[0];
        assert_eq!(s.text((0, 1)), "1.25");
        assert_eq!(s.text((0, 2)), "2.00");
        assert_eq!(s.merges, [((1, 0), (2, 1))]);
        assert_eq!(s.cells.len(), 4);
        let style = s.cells[&(1, 1)].style;
        assert!(style.bold && style.wrap && style.align == 1);
        assert_eq!((style.fg, style.bg), (Some(0x010203), Some(0x040506)));
        assert_eq!((s.heights[&3], s.widths[&3]), (0., 5.));
    }

    fn art(kind: usize, d: &[u8]) -> Vec<u8> {
        [
            &w(if kind == 0xf00b { 0x13 } else { 15 })[..],
            &w(kind),
            &l(d.len()),
            d,
        ]
        .concat()
    }
    fn control(sheet: &mut Vec<u8>, anchor: &[u8], kind: usize, state: usize, text: &str) {
        let mut body = anchor.to_vec();
        body.extend(art(0xf011, &[]));
        let tail = if text.is_empty() {
            vec![]
        } else {
            art(0xf00d, &[])
        };
        let sp = art(0xf004, &[&body[..], &tail].concat());
        sheet.extend(rec(0xec, &sp[..5]));
        sheet.extend(rec(CONT, &sp[5..sp.len() - tail.len()]));
        let mut obj = rec(0x15, &words(&[kind, 1, 0, 0, 0, 0, 0, 0, 0]));
        obj.extend(rec(0xa, &[0; 12]));
        obj.extend(rec(0x12, &words(&[state, 0, 0, 0])));
        obj.extend(rec(0, &[]));
        sheet.extend(rec(0x5d, &obj));
        if !tail.is_empty() {
            sheet.extend(rec(if kind == 11 { CONT } else { 0xec }, &tail));
            sheet.extend(rec(
                0x1b6,
                &words(&[0, 0, 0, 0, 0, text.encode_utf16().count(), 8, 0, 0]),
            ));
            let mut units = vec![1];
            units.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            sheet.extend(rec(CONT, &units));
            sheet.extend(rec(CONT, &[0; 8]));
        }
    }
    #[test]
    fn drawing_continues_after_text_runs() {
        let a = art(0xf010, &words(&[0, 0, 0, 0, 0, 2, 0, 2, 0]));
        let mut d = vec![];
        control(&mut d, &a, 11, 1, "First");
        let start = d.len();
        control(&mut d, &a, 12, 0, "Second");
        d[start..start + 2].copy_from_slice(&w(CONT));
        let file = crate::tests::fixture(
            "controls.xls",
            cfb(&stream(&[], &d), false, 512, "Workbook"),
        );
        let s = &parse(&file).unwrap()[0];
        assert!(!s.drawings);
        assert_eq!(s.shapes[0].text, "☑ First");
        assert_eq!(s.shapes[1].text, "○ Second");
    }
    #[test]
    fn controls_hidden_and_damaged_shapes() {
        let a = art(0xf010, &words(&[0, 1, 512, 3, 64, 4, 0, 5, 0]));
        let mut d = Vec::new();
        for (kind, state, text) in [
            (11, 1, "希望"),
            (11, 0, ""),
            (12, 1, ""),
            (12, 0, ""),
            (11, 2, ""),
            (6, 0, "注記"),
        ] {
            control(&mut d, &a, kind, state, text);
        }
        let mut unused = a.clone();
        unused.extend(art(0xf00b, &words(&[0x3bf, 2, 0])));
        control(&mut d, &unused, 6, 0, "表示");
        let mut hide = a.clone();
        hide.extend(art(0xf00b, &words(&[0x3bf, 2, 2])));
        control(&mut d, &hide, 6, 0, "秘密");
        let s = &workbook(&stream(&[], &d)).unwrap()[0];
        assert!(!s.drawings);
        assert_eq!(
            s.shapes.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["☑ 希望", "☐", "◉", "○", "▣", "注記", "表示"]
        );
        assert_eq!(s.shapes[0].start, (3.25, 1.5));
        assert!(s.shapes[5].boxed && !s.shapes[0].boxed);
        control(&mut d, &a, 8, 0, "");
        assert!(workbook(&stream(&[], &d)).unwrap()[0].drawings);
        d.extend(rec(0xec, &[0xff; 10]));
        let s = &workbook(&stream(&[], &d)).unwrap()[0];
        assert!(s.drawings && s.shapes.len() == 7);
    }
    #[test]
    fn damaged_drawings_preserve_cells() {
        let mut deep = vec![];
        for _ in 0..80 {
            deep = art(0xf003, &deep)
        }
        for broken in [rec(0xec, &deep), words(&[0xec, 65535]), rec(0x5d, &[0])] {
            let mut d = rec(0x27e, &words(&[0, 0, 0, 170, 0]));
            d.extend(broken);
            let s = &workbook(&stream(&[], &d)).unwrap()[0];
            assert!(s.drawings);
            assert_eq!(s.text((0, 0)), "42");
        }
    }
    #[test]
    fn nested_group_anchor() {
        let mut parent = art(0xf009, &words(&[0, 0, 0, 0, 100, 0, 100, 0]));
        parent.extend(art(0xf010, &words(&[0, 0, 0, 2, 0, 4, 0, 6, 0])));
        let parent = art(0xf004, &parent);
        let mut child = Vec::new();
        control(
            &mut child,
            &art(0xf00f, &words(&[25, 0, 50, 0, 75, 0, 100, 0])),
            14,
            0,
            "子",
        );
        let mut group = art(0xf003, &parent);
        set(&mut group, 4, parent.len() + 8 + 24 + 8 + 8);
        let mut d = rec(0xec, &group);
        d.extend(child);
        let s = &workbook(&stream(&[], &d)).unwrap()[0];
        assert!(!s.drawings);
        let shape = &s.shapes[0];
        assert_eq!(shape.text, "子");
        assert_eq!(shape.start, (4., 1.));
        assert_eq!(shape.end, (6., 3.));
    }
}
