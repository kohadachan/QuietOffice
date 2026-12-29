#[cfg(test)]
use crate::package::bounded;
use crate::{
    LARGE,
    package::{Attr, Node::*, Package, walk},
};
use std::{
    collections::{BTreeMap, HashMap},
    io::{Read, Seek},
};

type Res<T> = Result<T, String>;
mod drawing;
pub type Pos = (usize, usize);
pub type Area = (Pos, Pos);
const ROWS: usize = 1_048_576;
const COLS: usize = 16_384;
pub(crate) const LIMIT: usize = 2_000_000;

const INVALID: &str = "xlsx の構造が正しくありません";

const INDEX: &str = "行または列の番号が範囲外です";

#[derive(Default, Clone, Copy)]
pub struct Style {
    pub bold: bool,
    pub fg: Option<u32>,
    pub bg: Option<u32>,
    pub wrap: bool,
    pub align: i8,
    pub format: usize,
    pub copy_minus: bool,
}
pub struct Cell {
    pub text: String,
    pub numeric: bool,
    pub style: Style,
}
impl Cell {
    // Copy, search and the value bar must keep color-only negatives distinct.
    pub(crate) fn plain(&self) -> std::borrow::Cow<'_, str> {
        if self.style.copy_minus {
            format!("-{}", self.text).into()
        } else {
            self.text.as_str().into()
        }
    }
}
pub struct Shape {
    // Fractional (row, column) coordinates.
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub text: String,
    pub boxed: bool,
}
#[derive(Default)]
pub struct Sheet {
    pub(crate) objects: Vec<drawing::Object>,
    pub shapes: Vec<Shape>,
    pub name: String,
    pub hidden: bool,
    pub drawings: bool,
    pub cells: BTreeMap<Pos, Cell>,
    pub merges: Vec<Area>,
    pub size: Pos,
    pub heights: HashMap<usize, f64>,
    pub widths: HashMap<usize, f64>,
    pub height: f64,
    pub width: f64,
}
impl Sheet {
    #[cfg(test)]
    pub fn text(&self, p: Pos) -> &str {
        self.cells.get(&p).map_or("", |c| &c.text)
    }
    pub(crate) fn plain(&self, p: Pos) -> std::borrow::Cow<'_, str> {
        self.cells.get(&p).map_or("".into(), Cell::plain)
    }
    pub(crate) fn include(&mut self, (r, c): Pos) {
        self.size.0 = self.size.0.max(r + 1);
        self.size.1 = self.size.1.max(c + 1);
    }
}
pub fn column(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            return s;
        }
        c = c / 26 - 1;
    }
}
fn number(s: &str) -> Res<usize> {
    s.parse().map_err(|_| "番号が正しくありません".into())
}
fn index(s: &str, max: usize) -> Res<usize> {
    let n = number(s)?;
    if !(1..=max).contains(&n) {
        return Err(INDEX.into());
    }
    Ok(n - 1)
}
fn pos(s: &str) -> Res<Pos> {
    let i = s.find(|c: char| c.is_ascii_digit()).ok_or(INDEX)?;
    let mut c = 0;
    for b in s[..i].bytes() {
        if !b.is_ascii_alphabetic() || c > COLS {
            return Err(INDEX.into());
        }
        c = c * 26 + usize::from(b.to_ascii_uppercase() - 64);
    }
    if !(1..=COLS).contains(&c) {
        return Err(INDEX.into());
    }
    Ok((index(&s[i..], ROWS)?, c - 1))
}

impl Attr {
    fn id(&self, k: &str) -> Res<usize> {
        match self.get(k) {
            "" => Ok(0),
            s => number(s),
        }
    }
    fn dim(&self, k: &str, default: f64, max: f64) -> Res<f64> {
        let s = self.get(k);
        if s.is_empty() {
            return Ok(default);
        }
        s.parse()
            .ok()
            .filter(|n| (0.0..=max).contains(n))
            .ok_or_else(|| "行高または列幅が不正です".into())
    }
}
#[derive(Default)]
struct Book {
    wide_digits: bool,
    shared: Vec<String>,
    formats: HashMap<usize, String>,
    indexed: Option<[u32; 64]>,
    styles: Vec<Style>,
    mac: bool,
    cells: usize,
    bytes: usize,
    dimensions: usize,
}
pub(crate) fn workbook<R: Read + Seek>(
    mut pkg: Package<R>,
    workbook: &str,
    xml: &str,
) -> Res<crate::grid::Grid> {
    let links = pkg.links(workbook)?;
    let mut book = Book::default();
    let mut sheets = Vec::new();
    walk(xml, "workbook", |n, path, event| {
        match (n, event) {
            ("workbookPr", Open(a)) if path.len() == 1 => book.mac = a.yes("date1904"),
            ("sheet", Open(a)) if path.len() == 2 && path[1] == "sheets" => {
                let (kind, target) = links
                    .get(a.get("id"))
                    .ok_or("シートの参照先が不正または外部参照です")?;
                // Chart sheets have no cells; list them so the other sheets stay readable.
                let has_cells = matches!(kind.as_str(), "worksheet" | "");
                if sheets.len() >= 1024 || a.get("name").len() > 256 {
                    return Err(LARGE.into());
                }
                sheets.push((
                    Sheet {
                        name: a.get("name").into(),
                        hidden: matches!(a.get("state"), "hidden" | "veryHidden"),
                        height: 15.,
                        width: 64. / 7., // 8.43 characters plus padding
                        size: (1, 1),
                        drawings: !has_cells,
                        ..Default::default()
                    },
                    has_cells.then_some(target),
                ));
            }
            _ => {}
        }
        Ok(())
    })?;
    if sheets.is_empty() {
        return Err(INVALID.into());
    }
    let part = |kind: &str| links.values().find(|(k, _)| k == kind).map(|(_, v)| v);
    let mut theme = [None; 12];
    if let Some(p) = part("theme") {
        theme = palette(&pkg.part(p)?)?;
    }
    if let Some(p) = part("styles") {
        book.styles(&pkg.part(p)?, &theme)?;
    }
    if let Some(p) = part("sharedStrings") {
        let mut value = String::new();
        walk(&pkg.part(p)?, "sst", |n, path, e| {
            match (n, e) {
                ("t", Text(s)) if !phonetic(path) => value.push_str(s),
                ("si", Close) => {
                    if book.shared.len() >= LIMIT || value.len() > 131072 {
                        return Err(LARGE.into());
                    }
                    book.shared.push(cell_string(std::mem::take(&mut value)));
                }
                _ => {}
            }
            Ok(())
        })?;
    }
    let mut grid = crate::grid::Grid::default();
    let mut drawings = Vec::new();
    for (mut sheet, p) in sheets {
        if let Some(p) = p
            && let Some(id) = book.sheet(&pkg.part(p)?, &mut sheet)?
        {
            drawings.push((grid.sheets.len(), p, id));
        }
        grid.sheets.push(sheet);
    }
    // Read cell data first so optional images cannot use up the ZIP budget
    // needed for later worksheets.
    if !drawings.is_empty() {
        let mut media = drawing::Media::default();
        media.pictures.expected = pkg.image_count();
        for (i, p, id) in drawings {
            let sheet = &mut grid.sheets[i];
            if media.load(&mut pkg, p, &id, sheet).is_err() {
                sheet.drawings = true;
            }
        }
        grid.pictures = media.pictures;
    }
    Ok(grid)
}
fn phonetic(path: &[String]) -> bool {
    path.iter().any(|s| s == "rPh")
}

pub(crate) fn rgb(s: &str) -> Option<u32> {
    if !matches!(s.len(), 6 | 8) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(u32::from_str_radix(s, 16).ok()? & 0xffffff)
}
fn palette(xml: &str) -> Res<[Option<u32>; 12]> {
    let mut theme = [None; 12];
    let names = [
        "lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ];
    walk(xml, "theme", |n, path, e| {
        if let Open(a) = e
            && path.iter().rev().nth(1).is_some_and(|s| s == "clrScheme")
            && !path.iter().any(|s| s == "extraClrSchemeLst")
            && let Some(i) = names
                .iter()
                .position(|s| path.last().is_some_and(|v| v == s))
        {
            theme[i] = match n {
                "srgbClr" => rgb(a.get("val")),
                "sysClr" => rgb(a.get("lastClr")),
                _ => None,
            };
        }
        Ok(())
    })?;
    Ok(theme)
}
pub(crate) const INDEXED: [u32; 64] = [
    0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0, 0xffffff, 0xff0000,
    0x00ff00, 0x0000ff, 0xffff00, 0xff00ff, 0x00ffff, 0x800000, 0x008000, 0x000080, 0x808000,
    0x800080, 0x008080, 0xc0c0c0, 0x808080, 0x9999ff, 0x993366, 0xffffcc, 0xccffff, 0x660066,
    0xff8080, 0x0066cc, 0xccccff, 0x000080, 0xff00ff, 0xffff00, 0x00ffff, 0x800080, 0x800000,
    0x008080, 0x0000ff, 0x00ccff, 0xccffff, 0xccffcc, 0xffff99, 0x99ccff, 0xff99cc, 0xcc99ff,
    0xffcc99, 0x3366ff, 0x33cccc, 0x99cc00, 0xffcc00, 0xff9900, 0xff6600, 0x666699, 0x969696,
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];
// Replace the repeating pattern with a single colour. Coverage is measured
// in sixteenths, exact for gray patterns and approximate for strokes.
pub(crate) fn hatch(fg: Option<u32>, bg: Option<u32>, coverage: u32) -> u32 {
    let (fg, bg) = (fg.unwrap_or(0), bg.unwrap_or(0xffffff));
    [16, 8, 0].into_iter().fold(0, |rgb, shift| {
        let channel = |v: u32| (v >> shift) & 255u32;
        (rgb << 8) | ((channel(fg) * coverage + channel(bg) * (16 - coverage)) / 16)
    })
}
fn color(a: &Attr, theme: &[Option<u32>; 12], indexed: &[u32; 64]) -> Option<u32> {
    let v = rgb(a.get("rgb"))
        .or_else(|| *theme.get(number(a.get("theme")).ok()?)?)
        .or_else(|| indexed.get(number(a.get("indexed")).ok()?).copied())?;
    let t = match a.get("tint") {
        "" => return Some(v),
        s => s.parse::<f64>().ok()?,
    };
    if !(-1.0..=1.0).contains(&t) {
        return None;
    }
    // Change HSL lightness, preserving hue and saturation.
    let ch = [v >> 16, (v >> 8) & 255, v & 255];
    let l = f64::from(ch.iter().min()? + ch.iter().max()?) / 510.;
    let new = if t < 0. {
        l * (1. + t)
    } else {
        l + (1. - l) * t
    };
    let scale = if l == 0. || l == 1. {
        0.
    } else {
        new.min(1. - new) / l.min(1. - l)
    };
    Some(ch.into_iter().fold(0, |out, c| {
        out << 8
            | ((c as f64 - 255. * l) * scale + 255. * new)
                .round()
                .clamp(0., 255.) as u32
    }))
}

// ST_Xstring escapes UTF-16 units. Decode once so an escaped underscore
// followed by xHHHH_ stays literal, and combine surrogate pairs before display.
fn cell_string(value: String) -> String {
    if !value.contains("_x") && !value.contains('\r') {
        return value;
    }
    let mut units = Vec::with_capacity(value.len());
    let mut rest = value.as_str();
    while let Some((head, tail)) = rest.split_once("_x") {
        units.extend(head.encode_utf16());
        if tail.as_bytes().get(4) == Some(&b'_')
            && let Some(hex) = tail.get(..4)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(unit) = u16::from_str_radix(hex, 16)
        {
            units.push(if unit == 0 { 0xfffd } else { unit });
            rest = &tail[5..];
        } else {
            units.extend([95, 120]);
            rest = tail;
        }
    }
    units.extend(rest.encode_utf16());
    String::from_utf16_lossy(&units)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

#[derive(Default)]
struct Raw {
    kind: String,
    style: usize,
    value: String,
    formula: String,
    has_formula: bool,
    has_value: bool,
}
impl Book {
    fn styles(&mut self, xml: &str, theme: &[Option<u32>; 12]) -> Res<()> {
        let mut fonts = Vec::new();
        let mut fills = Vec::new();
        let mut indexed = INDEXED;
        // The optional palette normally follows the font and fill tables.
        if xml.contains("indexedColors") {
            let mut i = 0;
            walk(xml, "styleSheet", |n, path, e| {
                if let ("rgbColor", Open(a)) = (n, e)
                    && path.last().is_some_and(|p| p == "indexedColors")
                    && let Some(slot) = indexed.get_mut(i)
                {
                    *slot = rgb(a.get("rgb")).unwrap_or(*slot);
                    i += 1;
                }
                Ok(())
            })?;
        }
        self.indexed = Some(indexed);
        let mut coverage = 0;
        let mut paper = None;
        let mut sum = [0u64; 3];
        let mut samples = 0u64;
        let mut font = (false, None);
        let mut pgothic = false;
        let mut size = 0.;
        let mut fill = None;
        walk(xml, "styleSheet", |n, path, e| {
            let parent = path.last().map_or("", String::as_str);
            if fonts.len() + fills.len() + self.styles.len() + self.formats.len() > 300_000 {
                return Err(LARGE.into());
            }
            match (n, e) {
                ("numFmt", Open(a)) if path.len() == 2 && parent == "numFmts" => {
                    if a.get("formatCode").len() > 1024 {
                        return Err(LARGE.into());
                    }
                    self.formats
                        .insert(a.id("numFmtId")?, a.get("formatCode").into());
                }
                ("font", Open(_)) => font = (false, None),
                ("name", Open(a)) if parent == "font" && fonts.is_empty() => {
                    pgothic = matches!(a.get("val"), "ＭＳ Ｐゴシック" | "MS PGothic");
                }
                ("sz", Open(a)) if parent == "font" && fonts.is_empty() => {
                    size = a.get("val").parse::<f64>().unwrap_or_default();
                }
                ("font", Close) if fonts.is_empty() => {
                    self.wide_digits = pgothic && size == 11.;
                    fonts.push(font);
                }
                ("b", Open(a)) if parent == "font" => {
                    font.0 = !matches!(a.get("val"), "0" | "false")
                }
                ("color", Open(a)) if parent == "font" => font.1 = color(a, theme, &indexed),
                ("font", Close) => fonts.push(font),
                ("fill", Open(_)) => {
                    fill = None;
                    coverage = 0;
                    paper = None;
                    sum = [0; 3];
                    samples = 0;
                }
                ("patternFill", Open(a)) => {
                    coverage = match a.get("patternType") {
                        "" | "none" => 0,
                        "solid" => 16,
                        "gray0625" => 1,
                        "gray125" => 2,
                        "darkGray" => 12,
                        s if s.starts_with("light") => 4,
                        _ => 8,
                    };
                }
                ("fgColor", Open(a)) if coverage > 0 => fill = color(a, theme, &indexed),
                ("bgColor", Open(a)) if coverage > 0 => paper = color(a, theme, &indexed),
                ("color", Open(a)) if parent == "stop" => {
                    if let Some(c) = color(a, theme, &indexed) {
                        for (ch, shift) in sum.iter_mut().zip([16, 8, 0]) {
                            *ch += u64::from((c >> shift) & 255u32);
                        }
                        samples += 1;
                    }
                }
                ("fill", Close) => {
                    // Represent a gradient or hatch with one sampled color.
                    if (1..16).contains(&coverage) {
                        fill = Some(hatch(fill, paper, coverage));
                    } else if samples > 0 {
                        fill = Some(
                            sum.into_iter()
                                .fold(0, |rgb, n| (rgb << 8) | (n / samples) as u32),
                        );
                    }
                    fills.push(fill);
                }
                ("xf", Open(a)) if parent == "cellXfs" => {
                    let (bold, fg) = fonts.get(a.id("fontId")?).copied().unwrap_or_default();
                    self.styles.push(Style {
                        bold,
                        fg,
                        bg: fills.get(a.id("fillId")?).copied().flatten(),
                        format: a.id("numFmtId")?,
                        ..Default::default()
                    });
                }
                ("alignment", Open(a)) if path.iter().any(|s| s == "cellXfs") => {
                    let style = self.styles.last_mut().ok_or(INVALID)?;
                    style.align = match a.get("horizontal") {
                        "left" => -1,
                        "center" | "centerContinuous" => 1,
                        "right" => 2,
                        _ => 0,
                    };
                    style.wrap = a.yes("wrapText");
                }
                _ => {}
            }
            Ok(())
        })
    }
    fn cell(&mut self, raw: Raw) -> Res<Cell> {
        let mut style = self.styles.get(raw.style).copied().unwrap_or_default();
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
        let mut numeric = false;
        let v = raw.value;
        if v.len() > 131072 || raw.formula.len() > 131072 {
            return Err(LARGE.into());
        }
        let text = if raw.has_formula && v.is_empty() && !(raw.kind == "str" && raw.has_value) {
            format!("={}", raw.formula)
        } else if v.is_empty() {
            v
        } else {
            match raw.kind.as_str() {
                "s" => {
                    let s = self
                        .shared
                        .get(number(v.trim())?)
                        .ok_or("共有文字列の番号が範囲外です")?;
                    show(s, false)
                }
                "inlineStr" | "str" => show(&cell_string(v), false),
                "b" => match v.as_str() {
                    "1" | "true" => "TRUE".into(),
                    "0" | "false" => "FALSE".into(),
                    _ => return Err(INVALID.into()),
                },
                "" | "n" => {
                    numeric = true;
                    show(&v, true)
                }
                _ => v,
            }
        };
        self.bytes += text.len();
        if self.bytes > 256 * 1024 * 1024 {
            return Err(LARGE.into());
        }
        Ok(Cell {
            text,
            numeric,
            style,
        })
    }
    fn sheet(&mut self, xml: &str, s: &mut Sheet) -> Res<Option<String>> {
        let mut drawing = None;
        // MS PGothic 11 uses 8-pixel digits. Keep column boundaries aligned
        // with fixed-size pictures and their markers in Japanese workbooks.
        let width_scale = if self.wide_digits { 8. / 7. } else { 1. };
        let mut row = 0;
        let mut next_row = 0;
        let mut col = 0;
        let mut cell = None;
        let mut extension = None;
        walk(xml, "worksheet", |n, path, e| {
            // Extensions reuse local names (e.g. xm:f for validation lists
            // and sparklines). They are not worksheet cells or formulas.
            if let Some(depth) = extension {
                if matches!(e, Close) && path.len() == depth {
                    extension = None;
                }
                return Ok(());
            }
            match (n, e) {
                ("extLst", Open(_)) => extension = Some(path.len() + 1),
                ("dimension", Open(a)) => {
                    // Validate hints but never allocate based on them.
                    let hint = a.get("ref");
                    let (lo, hi) = hint.split_once(':').unwrap_or((hint, hint));
                    let (lo, hi) = (pos(lo)?, pos(hi)?);
                    if lo.0 > hi.0 || lo.1 > hi.1 {
                        return Err(INDEX.into());
                    }
                }
                ("sheetFormatPr", Open(a)) => {
                    s.height = a.dim("defaultRowHeight", s.height, 410.)?;
                    s.width = a.dim("defaultColWidth", s.width / width_scale, 256.)? * width_scale;
                }
                ("col", Open(a)) if path.len() == 1 || path.last().is_some_and(|p| p == "cols") => {
                    let lo = index(a.get("min"), COLS)?;
                    let hi = index(a.get("max"), COLS)?;
                    if lo > hi {
                        return Err(INDEX.into());
                    }
                    self.dimensions += hi - lo + 1;
                    if self.dimensions > LIMIT {
                        return Err(LARGE.into());
                    }
                    let width = if a.yes("hidden") {
                        0.
                    } else {
                        a.dim("width", s.width / width_scale, 256.)? * width_scale
                    };
                    for i in lo..=hi {
                        s.widths.insert(i, width);
                    }
                }
                ("row", Open(a))
                    if path.len() == 1 || path.last().is_some_and(|p| p == "sheetData") =>
                {
                    self.dimensions += 1;
                    if self.dimensions > LIMIT {
                        return Err(LARGE.into());
                    }
                    row = if a.get("r").is_empty() {
                        next_row
                    } else {
                        index(a.get("r"), ROWS)?
                    };
                    if row >= ROWS {
                        return Err(INDEX.into());
                    }
                    next_row = row + 1;
                    col = 0;
                    if a.yes("hidden") {
                        s.heights.insert(row, 0.);
                    } else if !a.get("ht").is_empty() {
                        s.heights.insert(row, a.dim("ht", s.height, 410.)?);
                    }
                }
                ("c", Open(a)) => {
                    if cell.is_some() {
                        return Err(INVALID.into());
                    }
                    self.cells += 1;
                    if self.cells > LIMIT {
                        return Err(LARGE.into());
                    }
                    let p = if a.get("r").is_empty() {
                        (row, col)
                    } else {
                        pos(a.get("r"))?
                    };
                    if p.1 >= COLS {
                        return Err(INDEX.into());
                    }
                    col = p.1 + 1;
                    cell = Some((
                        p,
                        Raw {
                            kind: a.get("t").into(),
                            style: a.id("s")?,
                            ..Default::default()
                        },
                    ));
                }
                ("v", Open(_)) if path.last().is_some_and(|tag| tag == "c") => {
                    cell.as_mut().ok_or(INVALID)?.1.has_value = true;
                }
                ("f", Open(_)) if path.last().is_some_and(|tag| tag == "c") => {
                    cell.as_mut().ok_or(INVALID)?.1.has_formula = true;
                }
                ("v" | "t" | "f", Text(t)) if cell.is_some() && !phonetic(path) => {
                    let raw = &mut cell.as_mut().ok_or(INVALID)?.1;
                    if n == "f" && path.iter().rev().nth(1).is_some_and(|tag| tag == "c") {
                        raw.formula.push_str(t)
                    } else if n != "f" {
                        raw.value.push_str(t)
                    }
                }
                ("c", Close) => {
                    let (p, raw) = cell.take().ok_or(INVALID)?;
                    s.include(p);
                    if s.cells.insert(p, self.cell(raw)?).is_some() {
                        return Err("セル番地が重複しています".into());
                    }
                }
                ("mergeCell", Open(a)) => {
                    let (l, r) = a.get("ref").split_once(':').ok_or("結合範囲が不正です")?;
                    let (lo, hi) = (pos(l)?, pos(r)?);
                    if lo.0 > hi.0 || lo.1 > hi.1 || lo == hi {
                        return Err("結合範囲が不正です".into());
                    }
                    if s.merges.len() >= 50_000 {
                        return Err(LARGE.into());
                    }
                    s.include(hi);
                    s.merges.push((lo, hi));
                }
                ("drawing", Open(a)) if path.len() == 1 && !a.rel_id().is_empty() => {
                    drawing = Some(a.rel_id().to_owned());
                }
                ("drawing" | "legacyDrawing" | "picture" | "oleObjects" | "controls", Open(_)) => {
                    s.drawings = true;
                    extension = Some(path.len() + 1);
                }
                _ => {}
            }
            Ok(())
        })?;
        validate_merges(&mut s.merges)?;
        Ok(drawing)
    }
}
// At each row boundary the active column intervals must be disjoint.
pub(crate) fn validate_merges(areas: &mut [Area]) -> Res<()> {
    areas.sort_unstable();
    let mut ends = areas.to_vec();
    ends.sort_unstable_by_key(|a| a.1.0);
    let mut end = 0;
    let mut active = BTreeMap::new();
    for &((row, left), (_, right)) in areas.iter() {
        while end < ends.len() && ends[end].1.0 < row {
            active.remove(&ends[end].0.1);
            end += 1;
        }
        if active
            .range(..=right)
            .next_back()
            .is_some_and(|(_, r)| *r >= left)
        {
            return Err("結合範囲が重複しています".into());
        }
        active.insert(left, right);
    }
    Ok(())
}

pub(crate) fn builtin(id: usize) -> &'static str {
    match id {
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "$#,##0;($#,##0)",
        6 => "$#,##0;[Red]($#,##0)",
        7 => "$#,##0.00;($#,##0.00)",
        8 => "$#,##0.00;[Red]($#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        14 => "yyyy/m/d",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "yyyy/m/d h:mm",
        27 | 36 | 50 | 57 => "ge.m.d",
        28 | 29 | 51 | 54 | 58 => "ggge年m月d日",
        30 => "m/d/yy",
        31 => "yyyy年m月d日",
        32 => "h時mm分",
        33 => "h時mm分ss秒",
        34 | 52 | 55 => "yyyy年m月",
        35 | 53 | 56 => "m月d日",
        37 => "#,##0;(#,##0)",
        38 => "#,##0;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        41 => "_ #,##0_ ;_ -#,##0_ ;_ \"-\"_ ;_ @_ ",
        42 => "_ $#,##0_ ;_ $-#,##0_ ;_ $\"-\"_ ;_ @_ ",
        43 => "_ #,##0.00_ ;_ -#,##0.00_ ;_ \"-\"_ ;_ @_ ",
        44 => "_ $#,##0.00_ ;_ $-#,##0.00_ ;_ $\"-\"_ ;_ @_ ",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        _ => "",
    }
}

enum Token {
    Literal(String),
    Digits(String),
    Date(char, usize),
    General,
    Percent,
    At,
}
use Token::*;
fn format_color(s: &str, indexed: &[u32; 64]) -> Option<u32> {
    Some(match s {
        "black" | "黒" => 0,
        "white" | "白" => 0xffffff,
        "red" | "赤" => 0xff0000,
        "green" | "緑" => 0x00ff00,
        "blue" | "青" => 0x0000ff,
        "yellow" | "黄" => 0xffff00,
        "magenta" | "紫" => 0xff00ff,
        "cyan" | "水" => 0x00ffff,
        _ => {
            let i = s
                .strip_prefix("color")
                .or_else(|| s.strip_prefix('色'))?
                .trim()
                .parse::<usize>()
                .ok()?;
            if !(1..=56).contains(&i) {
                return None;
            }
            indexed[7 + i]
        }
    })
}
fn tokens(
    fmt: &str,
    indexed: &[u32; 64],
    colors: &mut [Option<u32>; 4],
) -> Option<Vec<Vec<Token>>> {
    // Collapse the General keyword so that its letters are not read as date codes.
    let fmt = fmt
        .replace("General", "\u{e000}")
        .replace("G/標準", "\u{e000}");
    let mut sections = vec![vec![]];
    let mut it = fmt.chars().peekable();
    while let Some(c) = it.next() {
        let mut take_until = |end| {
            let mut out = String::new();
            loop {
                let x = it.next()?;
                if x == end {
                    return Some(out);
                }
                out.push(x)
            }
        };
        let token = match c {
            ';' => {
                if sections.len() == 4 {
                    return None;
                }
                sections.push(vec![]);
                continue;
            }
            '\u{e000}' => General,
            '"' => Literal(take_until('"')?),
            '\\' => Literal(it.next()?.to_string()),
            // The character after an asterisk only pads the column width.
            '*' => {
                it.next()?;
                continue;
            }
            '_' => {
                it.next()?;
                Literal(" ".into())
            }
            '[' => {
                let original = take_until(']')?;
                let s = original.to_ascii_lowercase();
                match s.as_str() {
                    "h" | "hh" => Date('H', s.len()),
                    _ if let Some(ink) = format_color(&s, indexed) => {
                        colors[sections.len() - 1] = Some(ink);
                        continue;
                    }
                    _ if s.starts_with('$') => Literal(original[1..].split('-').next()?.into()),
                    _ => return None,
                }
            }
            '@' => At,
            '%' => Percent,
            // Accounting masks pad the zero section after a literal dash.
            // For numeric alignment or fractions keep the original value.
            '?' if sections.len() == 3
                && !matches!(it.peek(), Some('/' | '0' | '#' | '.'))
                && !matches!(sections.last()?.last(), Some(Digits(_))) =>
            {
                Literal(" ".into())
            }
            '0' | '#' | '.'
                if c != '.'
                    || (matches!(it.peek(), Some('0' | '#'))
                        && !matches!(sections.last()?.last(), Some(Date('s', _)))) =>
            {
                let mut pattern = c.to_string();
                while it.peek().is_some_and(|ch| "0#,.".contains(*ch)) {
                    pattern.push(it.next()?);
                }
                Digits(pattern)
            }
            _ if c.eq_ignore_ascii_case(&'a')
                && it.peek().is_some_and(|x| x.eq_ignore_ascii_case(&'m')) =>
            {
                for x in "m/pm".chars() {
                    if !it.next()?.eq_ignore_ascii_case(&x) {
                        return None;
                    }
                }
                Date('p', 1)
            }
            _ if "ymdhsage".contains(c.to_ascii_lowercase()) => {
                let mut len = 1;
                while it.peek().is_some_and(|x| x.eq_ignore_ascii_case(&c)) {
                    len += 1;
                    it.next();
                }
                Date(c.to_ascii_lowercase(), len)
            }
            _ if c.is_ascii_alphabetic() || "?]".contains(c) => return None,
            _ => Literal(c.to_string()),
        };
        sections.last_mut()?.push(token);
    }
    Some(sections)
}
pub(crate) fn display(raw: &str, fmt: &str, numeric: bool, mac: bool) -> String {
    let mut style = Style::default();
    let mut s = display_cell(raw, fmt, numeric, mac, &mut style, &INDEXED);
    if style.copy_minus {
        s.insert(0, '-');
    }
    s
}
pub(crate) fn display_cell(
    raw: &str,
    fmt: &str,
    numeric: bool,
    mac: bool,
    style: &mut Style,
    indexed: &[u32; 64],
) -> String {
    let plain = || if numeric { general(raw) } else { raw.into() };
    if fmt.is_empty() || (!numeric && !fmt.contains('@') && !fmt.contains(';')) {
        return plain();
    }
    if let Some((text, color, copy_minus)) = formatted(raw, fmt, numeric, mac, indexed) {
        style.fg = color.or(style.fg);
        style.copy_minus = copy_minus;
        text
    } else {
        plain()
    }
}
// Hide binary noise such as 0.30000000000000004; Excel shows about ten digits.
fn general(raw: &str) -> String {
    let n = raw.trim().parse::<f64>().unwrap_or(f64::NAN);
    if !raw.contains(['.', 'e', 'E']) || !n.is_finite() {
        return raw.into();
    }
    let digits = if n.abs() < 1. { 8 } else { 9 };
    let digits = if n.abs() >= 1e9 { 14 } else { digits };
    let short: f64 = format!("{n:.digits$e}").parse().unwrap_or(n);
    if n == 0. || (1e-4..1e15).contains(&n.abs()) {
        short.to_string()
    } else {
        format!("{short:E}")
    }
}
fn formatted(
    raw: &str,
    fmt: &str,
    numeric: bool,
    mac: bool,
    indexed: &[u32; 64],
) -> Option<(String, Option<u32>, bool)> {
    let mut colors = [None; 4];
    let parts = tokens(fmt, indexed, &mut colors)?;
    if !numeric {
        let part = if parts.len() == 1 {
            parts.first()?
        } else {
            parts.get(3)?
        };
        if parts.len() == 1 && !part.iter().any(|t| matches!(t, At)) {
            return None;
        }
        let mut out = String::new();
        for t in part {
            match t {
                Literal(s) => out += s,
                At if out.len() + raw.len() <= 131072 => out += raw,
                _ => return None,
            }
        }
        return Some((out, colors[if parts.len() == 1 { 0 } else { 3 }], false));
    }
    let n = raw.trim().parse::<f64>().ok().filter(|x| x.is_finite())?;
    let i = if n < 0. && parts.len() > 1 {
        1
    } else if n == 0. && parts.len() > 2 {
        2
    } else {
        0
    };
    let part = parts.get(i)?;
    if part.is_empty() {
        return Some((String::new(), colors[i], false));
    }
    if part.iter().any(|t| matches!(t, Date(..))) {
        return Some((
            date(if i == 1 { -n } else { n }, part, mac)?,
            colors[i],
            false,
        ));
    }
    let percent = part.iter().filter(|t| matches!(t, Percent)).count();
    if percent > 1 {
        return None;
    }
    let mut out = String::new();
    let mut found = false;
    for t in part {
        match t {
            Literal(l) => out += l,
            Percent => out.push('%'),
            General if !found => {
                found = true;
                out += general(raw.trim()).trim_start_matches('-');
            }
            Digits(pattern) if !found => {
                found = true;
                // Scaling commas can follow the fraction or precede the decimal point.
                let number = pattern.trim_end_matches(',');
                let (scaled, frac) = number.split_once('.').unwrap_or((number, ""));
                let int = scaled.trim_end_matches(',');
                let commas = (pattern.len() - number.len() + scaled.len() - int.len()) as i32;
                let x = n.abs() * if percent == 1 { 100. } else { 1. } / 1000f64.powi(commas);
                if !x.is_finite() {
                    return None;
                }
                let group = int.contains(',');
                let min = int.matches('0').count();
                let int = int.replace(',', "");
                if !int.chars().all(|c| c == '#' || c == '0')
                    || int.contains("0#")
                    || frac.len() > 15
                    || frac.contains("#0")
                    || !frac.chars().all(|c| c == '#' || c == '0')
                {
                    return None;
                }
                let places = frac.len();
                if x >= 1e15 {
                    return None;
                }
                let scale = 10f64.powi(places as i32);
                let rounded = format!(
                    "{:.*}",
                    places,
                    if x * scale < 1e15 {
                        let scaled = x * scale;
                        // Binary scaling can put an exact decimal tie just
                        // below .5. Reconstruct 15 significant digits only
                        // in this narrow interval, then round away from zero.
                        let gap = 0.5 - scaled.fract();
                        let corrected = if gap > 0. && gap <= scaled * f64::EPSILON * 2. {
                            format!("{scaled:.14e}").parse::<f64>().ok()?
                        } else {
                            scaled
                        };
                        corrected.round() / scale
                    } else {
                        x
                    }
                );
                if rounded == "inf" {
                    return None;
                }
                let (whole, decimal) = rounded.split_once('.').unwrap_or((&rounded, ""));
                let whole = format!("{whole:0>min$}");
                if min > 0 || whole != "0" {
                    for (j, ch) in whole.chars().enumerate() {
                        if group && j > 0 && (whole.len() - j).is_multiple_of(3) {
                            out.push(',')
                        }
                        out.push(ch)
                    }
                }
                let end = decimal
                    .trim_end_matches('0')
                    .len()
                    .max(frac.matches('0').count());
                if end > 0 {
                    out.push('.');
                    out += decimal.get(..end)?;
                }
            }
            _ => return None,
        }
    }
    if found && i == 0 && n < 0. {
        out.insert(0, '-')
    }
    let copy_minus = i == 1
        && found
        && colors[i].is_some()
        && !out.is_empty()
        && !out.contains(['-', '−', '－', '△', '▲', '▽', '▼', '(', '（']);
    Some((out, colors[i], copy_minus))
}

// March-based Gregorian cycles, counted from 0000-03-01.
fn civil(day: i64) -> (i64, i64, i64) {
    if day == 60 {
        return (1900, 2, 29);
    }
    let z = day - i64::from(day > 60) - 25568 + 719468;
    let era = z / 146097;
    let d = z % 146097;
    let y = (d - d / 1460 + d / 36524 - d / 146096) / 365;
    let doy = d - (365 * y + y / 4 - y / 100);
    let m = (5 * doy + 2) / 153;
    (
        era * 400 + y + i64::from(m >= 10),
        if m < 10 { m + 3 } else { m - 9 },
        doy - (153 * m + 2) / 5 + 1,
    )
}
fn era(y: i64, m: i64, d: i64) -> Option<(&'static str, i64)> {
    let key = y * 10000 + m * 100 + d;
    for (start, name) in [
        (20190501, "令和"),
        (19890108, "平成"),
        (19261225, "昭和"),
        (19120730, "大正"),
        (18680908, "明治"),
    ] {
        if key >= start {
            return Some((name, y - start / 10000 + 1));
        }
    }
    None
}
fn date(n: f64, part: &[Token], mac: bool) -> Option<String> {
    if !(0.0..2958466.).contains(&n) {
        return None;
    }
    let ampm = part.iter().any(|t| matches!(t, Date('p', _)));
    let tenths = part.iter().any(|t| matches!(t, Digits(_)));
    let ticks = (n * 864000.).round() as i64;
    let seconds = if tenths {
        ticks / 10
    } else {
        (n * 86400.).round() as i64
    };
    // Keep the date and time on the same side of midnight after rounding.
    let day = if part
        .iter()
        .any(|t| matches!(t, Date('h' | 'H' | 's' | 'p', _)))
    {
        seconds / 86400
    } else {
        n.floor() as i64
    } + if mac { 1462 } else { 0 };
    let (y, m, d) = if day == 0 { (1900, 1, 0) } else { civil(day) };
    if y > 9999 {
        return None;
    }
    let weekday = ((day + 6) % 7) as usize;
    let hour = seconds / 3600 % 24;
    let mut out = String::new();
    let mut prev = ' ';
    for (i, t) in part.iter().enumerate() {
        let (c, w) = match t {
            Literal(l) => {
                out += l;
                continue;
            }
            Digits(s) if s == "0" && prev == 's' && out.ends_with('.') => {
                out += &(ticks % 10).to_string();
                continue;
            }
            Date(c, w) => (*c, *w),
            _ => return None,
        };
        let val = match (c, w) {
            ('y', 1 | 2) => y % 100,
            ('y', 4) => y,
            ('m', 1 | 2)
                if matches!(prev, 'h' | 'H')
                    || matches!(
                        part[i + 1..].iter().find(|x| !matches!(x, Literal(_))),
                        Some(Date('s', _))
                    ) =>
            {
                seconds / 60 % 60
            }
            ('m', 1 | 2) => m,
            ('d', 1 | 2) => d,
            ('h', 1 | 2) => {
                if ampm {
                    (hour + 11) % 12 + 1
                } else {
                    hour
                }
            }
            ('H', 1 | 2) => seconds / 3600,
            ('s', 1 | 2) => seconds % 60,
            ('p', _) => {
                out += if hour < 12 { "AM" } else { "PM" };
                continue;
            }
            ('a' | 'd' | 'm', 3 | 4) => {
                let name = match c {
                    'a' => [
                        "日曜日",
                        "月曜日",
                        "火曜日",
                        "水曜日",
                        "木曜日",
                        "金曜日",
                        "土曜日",
                    ][weekday],
                    'd' => [
                        "Sunday",
                        "Monday",
                        "Tuesday",
                        "Wednesday",
                        "Thursday",
                        "Friday",
                        "Saturday",
                    ][weekday],
                    _ => [
                        "January",
                        "February",
                        "March",
                        "April",
                        "May",
                        "June",
                        "July",
                        "August",
                        "September",
                        "October",
                        "November",
                        "December",
                    ][(m - 1) as usize],
                };
                out += if w == 3 { &name[..3] } else { name };
                prev = c;
                continue;
            }
            ('g', 1..=3) => {
                let name = era(y, m, d)?.0;
                out += match w {
                    1 => match name {
                        "令和" => "R",
                        "平成" => "H",
                        "昭和" => "S",
                        "大正" => "T",
                        _ => "M",
                    },
                    2 => &name[..3],
                    _ => name,
                };
                prev = c;
                continue;
            }
            ('e', 1 | 2) if prev == 'g' => era(y, m, d)?.1,
            _ => return None,
        };
        out += &format!("{val:0w$}");
        prev = c;
    }
    Some(out)
}

#[cfg(test)]
pub(crate) fn parse(input: impl Read + Seek) -> Res<Vec<Sheet>> {
    match crate::package::parse(input)? {
        crate::Document::Excel(g) => Ok(g.sheets),
        _ => Err(INVALID.into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn sample(data: &str, mode: &str) -> Cursor<Vec<u8>> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, xml: &str| {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(xml.as_bytes()).unwrap();
        };
        put(
            "_rels/.rels",
            r#"<Relationships><Relationship Id="r1" Type="pkg/officeDocument" Target="/xl/main.xml"/></Relationships>"#,
        );
        put(
            "xl/main.xml",
            r#"<workbook xmlns:r="r"><workbookPr date1904="true"/><sheets><sheet name="架空 &amp; A" r:id="b" state="veryHidden"/><sheet name="集計" r:id="a"/></sheets><extLst><ext><x15:workbookPr chartTrackingRefBase="1"/></ext></extLst></workbook>"#,
        );
        put(
            "xl/_rels/main.xml.rels",
            &format!(
                r#"<Relationships>
 <Relationship Id="a" Type="x/worksheet" Target="sheets/one.xml"/>
 <Relationship Id="b" Type="x/worksheet" Target="../data/two.xml" {mode}/>
 <Relationship Id="s" Type="x/sharedStrings" Target="words.xml"/>
 <Relationship Id="f" Type="x/styles" Target="custom.xml"/>
 <Relationship Id="t" Type="x/theme" Target="colors.xml"/>
 <Relationship Id="x" Type="x/externalLink" TargetMode="External" Target="https://example.invalid"/>
 </Relationships>"#
            ),
        );
        put(
            "xl/sheets/one.xml",
            "<worksheet><sheetData><row><c><v>42</v></c></row></sheetData></worksheet>",
        );
        put(
            "xl/words.xml",
            r#"<sst><si><r><t>仮</t></r><rPh><t>かり</t></rPh><r><t> &amp; &#x41;</t></r></si><si><t>住所_x000D_&#10;電話</t></si></sst>"#,
        );
        put(
            "xl/colors.xml",
            r#"<a:theme xmlns:a="a"><a:clrScheme><a:dk1><a:sysClr lastClr="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1></a:clrScheme></a:theme>"#,
        );
        put(
            "xl/custom.xml",
            r#"<styleSheet>
 <numFmts><numFmt numFmtId="165" formatCode="0.0%"/></numFmts>
 <fonts><font/><font><b/><color theme="1" tint="0.5"/></font><font><color indexed="10"/></font></fonts>
 <fills><fill/><fill><patternFill patternType="solid"><fgColor rgb="FF123456"/></patternFill></fill></fills>
 <cellXfs><xf/><xf fontId="1" fillId="1" numFmtId="165"><alignment wrapText="1" horizontal="center"/></xf><xf numFmtId="14" fontId="2"/><xf numFmtId="55"/><xf numFmtId="56"/><xf numFmtId="57"/><xf numFmtId="58"/></cellXfs><dxfs><dxf><numFmt numFmtId="165" formatCode="0.000"/></dxf></dxfs></styleSheet>"#,
        );
        put("data/two.xml", &format!("<worksheet>{data}</worksheet>"));
        Cursor::new(z.finish().unwrap().into_inner())
    }

    #[test]
    fn number_section_color_is_local_and_plain_text_retains_negative_signs() {
        let mut b = Book::default();
        b.styles.push(Style {
            format: 165,
            fg: Some(0x234567),
            ..Default::default()
        });
        b.formats.insert(165, "#,##0;[Red]#,##0".into());
        let mut sheet = Sheet::default();
        b.sheet(r#"<worksheet><sheetData><row><c r="A1"><v>-1234</v></c><c r="B1"><v>1234</v></c></row></sheetData></worksheet>"#, &mut sheet).unwrap();
        for (c, color) in [0xff0000, 0x234567].into_iter().enumerate() {
            assert_eq!(sheet.text((0, c)), "1,234");
            assert_eq!(sheet.cells[&(0, c)].style.fg, Some(color));
        }
        let mut grid = crate::grid::Grid::from(vec![sheet]);
        grid.end = (0, 1);
        assert_eq!(
            String::from_utf16(&grid.tsv().unwrap()).unwrap(),
            "-1,234\t1,234"
        );
        let mut v = crate::View {
            zoom: 1.,
            ..Default::default()
        };
        grid.start(&mut v);
        grid.find(&mut v, "1,234", false);
        assert_eq!(grid.anchor, (0, 1));
        grid.find(&mut v, "-1,234", false);
        assert_eq!(grid.anchor, (0, 0));
        assert!(v.message.is_empty());
        grid.find(&mut v, "1,234", true);
        assert_eq!(grid.anchor, (0, 1));
        grid.find(&mut v, "1,234", false);
        assert_eq!(grid.anchor, (0, 0));
        let mut palette = INDEXED;
        palette[9] = 0x456123;
        for (fmt, text, color, minus) in [
            ("0;[赤]-0", "-9", 0xff0000, false),
            ("0;[RED](0)", "(9)", 0xff0000, false),
            ("0;[Color2]0", "9", 0x456123, true),
        ] {
            let mut style = Style::default();
            assert_eq!(
                display_cell("-9", fmt, true, false, &mut style, &palette),
                text
            );
            assert_eq!((style.fg, style.copy_minus), (Some(color), minus));
        }
    }

    #[test]
    fn empty_shared_cells_do_not_hide_the_rest_of_the_workbook() {
        let mut b = Book::default();
        b.shared.push("残る文字".into());
        let mut s = Sheet::default();
        let xml = r#"<worksheet><sheetData><row><c r="A1" t="s"/><c r="B1" t="s"><v/></c><c r="C1" t="s"><v>0</v></c><c r="D1"><v>42</v></c></row></sheetData></worksheet>"#;
        b.sheet(xml, &mut s).unwrap();
        for (i, want) in ["", "", "残る文字", "42"].into_iter().enumerate() {
            assert_eq!(s.text((0, i)), want);
        }
        assert!(
            b.sheet(&xml.replace("<v>0", "<v>99"), &mut Sheet::default())
                .is_err()
        );
    }

    #[test]
    fn japanese_builtin_dates_and_original_palette() {
        let sheets = parse(sample(r#"<sheetData><row><c s="3"><v>42124</v></c><c s="4"><v>42124</v></c><c s="5"><v>42124</v></c><c s="6"><v>42124</v></c></row></sheetData>"#,"")).unwrap();
        for (i, t) in ["2019年5月", "5月1日", "R1.5.1", "令和1年5月1日"]
            .iter()
            .enumerate()
        {
            assert_eq!(sheets[0].text((0, i)), *t);
        }
        let colors = palette(r#"<theme><themeElements><clrScheme><accent1><srgbClr val="FF0000"/></accent1></clrScheme></themeElements>
         <extraClrSchemeLst><extraClrScheme><clrScheme><accent1><srgbClr val="00FF00"/></accent1></clrScheme></extraClrScheme></extraClrSchemeLst></theme>"#).unwrap();
        assert_eq!(colors[4], Some(0xff0000));
    }
    #[test]
    fn excel_escaped_strings_decode_once_in_all_cell_sources() {
        let sheets = parse(sample(
            r#"<sheetData><row><c t="s"><v>1</v></c>
          <c t="inlineStr"><is><t>一_x000d_二</t></is></c>
          <c t="str"><f>TEST()</f><v>三_x000D__x000A_四</v></c>
          <c t="inlineStr"><is><t>_x005F_x000D_</t></is></c>
          <c t="str"><v>_xD83D__xDE00__xGGGG_</v></c></row></sheetData>"#,
            "",
        ))
        .unwrap();
        for (i, t) in ["住所\n電話", "一\n二", "三\n四", "_x000D_", "😀_xGGGG_"]
            .iter()
            .enumerate()
        {
            assert_eq!(sheets[0].text((0, i)), *t);
        }
    }
    #[test]
    fn gradients_hatches_and_late_workbook_palette_preserve_visible_contrast() {
        let mut b = Book::default();
        let xml = format!(
            r#"<styleSheet><fonts><font><color rgb="FFFFFF"/></font><font><color indexed="10"/></font></fonts>
         <fills><fill><gradientFill><stop position="0"><color indexed="10"/></stop><stop position="1"><color rgb="304050"/></stop></gradientFill></fill>
         <fill><patternFill patternType="solid"><fgColor indexed="10"/></patternFill></fill>
         <fill><patternFill patternType="darkGrid"><fgColor rgb="202020"/><bgColor rgb="404040"/></patternFill></fill></fills>
         <cellXfs><xf fontId="0" fillId="0"/><xf fontId="1" fillId="1"/><xf fillId="2"/></cellXfs>
         <colors><indexedColors>{}<rgbColor rgb="FF102030"/></indexedColors></colors></styleSheet>"#,
            r#"<rgbColor rgb="000000"/>"#.repeat(10)
        );
        b.styles(&xml, &[None; 12]).unwrap();
        assert_eq!(
            (b.styles[0].fg, b.styles[0].bg),
            (Some(0xffffff), Some(0x203040))
        );
        assert_eq!(
            (b.styles[1].fg, b.styles[1].bg),
            (Some(0x102030), Some(0x102030))
        );
        assert_eq!(b.styles[2].bg, Some(0x303030));
    }
    #[test]
    fn hatches_with_omitted_or_automatic_background_keep_text_readable() {
        let mut theme = [None; 12];
        theme[1] = Some(0);
        for bg in ["", r#"<bgColor indexed="64"/>"#, r#"<bgColor auto="1"/>"#] {
            let mut b = Book::default();
            b.styles(&format!(r#"<styleSheet><fills><fill><patternFill patternType="lightUp"><fgColor theme="1"/>{bg}</patternFill></fill></fills><cellXfs><xf fillId="0"/></cellXfs></styleSheet>"#), &theme).unwrap();
            assert_eq!(b.styles[0].bg, Some(0xbfbfbf));
        }
        for (pattern, expected) in [
            ("gray125", 0xa5bcd0),
            ("gray0625", 0xb1c9df),
            ("darkGray", 0x2f353b),
            ("lightGray", 0x8da1b2),
        ] {
            let mut b = Book::default();
            b.styles(&format!(r#"<styleSheet><fills><fill><patternFill patternType="{pattern}"><bgColor rgb="FFBDD7EE"/></patternFill></fill></fills><cellXfs><xf fillId="0"/></cellXfs></styleSheet>"#), &theme).unwrap();
            assert_eq!(b.styles[0].bg, Some(expected), "{pattern}");
        }
    }
    #[test]
    fn relationships_types_styles_and_layout() {
        let sheets=parse(sample(r#"<cols><col min="1" max="2" width="20"/><col min="3" max="3" hidden="1"/></cols>
 <sheetData><row r="1" ht="31"><c t="s"><v>0</v></c>
 <c t="inlineStr"><is><r><t>一</t></r><rPh><t>いち</t></rPh><r><t>二</t></r></is></c>
 <c t="b"><v>1</v></c><c t="e"><v>#N/A</v></c><c t="str"><f>TEST()</f><v>保存</v></c>
 <c s="1"><f>1/2</f><v>0.5</v></c><c><f>A1&amp;B1</f><v/></c><c s="2"><v>0</v></c></row>
 <row r="2" hidden="true"/></sheetData><mergeCells><mergeCell ref="A3:XFD1048576"/></mergeCells><drawing/>"#,"")).unwrap();
        let s = &sheets[0];
        assert_eq!(s.name, "架空 & A");
        assert!(s.hidden && s.drawings);
        assert_eq!(sheets[1].text((0, 0)), "42");
        for (i, t) in [
            "仮 & A", "一二", "TRUE", "#N/A", "保存", "50.0%", "=A1&B1", "1904/1/1",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(s.text((0, i)), *t)
        }
        assert_eq!(
            (s.widths[&1], s.widths[&2], s.heights[&0], s.heights[&1]),
            (20., 0., 31., 0.)
        );
        assert_eq!(s.merges, [((2, 0), (ROWS - 1, COLS - 1))]);
        assert_eq!(s.cells.len(), 8);
        let style = s.cells[&(0, 5)].style;
        assert!(style.bold && style.wrap);
        assert_eq!(
            (style.fg, style.bg, style.align),
            (Some(0x808080), Some(0x123456), 1)
        );
        assert_eq!(s.cells[&(0, 7)].style.fg, Some(0xff0000));
    }
    #[test]
    fn validation_and_sparkline_extensions_do_not_change_cell_values() {
        let sheets = parse(Cursor::new(crate::tests::fixture("validation.xlsx", sample(r#"
            <sheetData><row><c><v>42</v><extLst><ext><xm:f>other</xm:f><xm:v>0</xm:v></ext></extLst></c>
            <c><f>A1+1</f><v>43</v></c><c><f>A1+2</f></c></row></sheetData>
            <extLst><ext><x14:dataValidations><x14:dataValidation><x14:formula1>
            <xm:f>集計!$A$1:$A$5</xm:f></x14:formula1></x14:dataValidation></x14:dataValidations></ext>
            <ext><x14:sparkline><xm:f>Sheet1!A1:C1</xm:f></x14:sparkline></ext></extLst>"#, "").into_inner()))).unwrap();
        assert_eq!(sheets.len(), 2);
        assert_eq!(sheets[0].text((0, 0)), "42");
        assert_eq!(sheets[0].text((0, 1)), "43");
        assert_eq!(sheets[0].text((0, 2)), "=A1+2");
        assert_eq!(sheets[1].text((0, 0)), "42");
    }
    #[test]
    fn controls_and_ole_anchors_are_not_sheet_rows_or_columns() {
        for tag in ["controls", "oleObjects"] {
            let xml = format!(
                r#"<sheetData><row>
            <c t="str"><f>IF(1,"",0)</f><v></v></c><c t="str"><f>IF(1,"",0)</f><v/></c>
            <c><f>1+2</f><v/></c><c s="2"><v>0</v></c></row></sheetData>
            <{tag}><anchor><from><xdr:col>1</xdr:col><xdr:row>1</xdr:row></from></anchor></{tag}>"#
            );
            let s = &parse(sample(&xml, "")).unwrap()[0];
            assert!(s.drawings);
            assert!(s.widths.is_empty() && s.heights.is_empty());
            assert_eq!(
                [0, 1, 2, 3].map(|i| s.text((0, i))),
                ["", "", "=1+2", "1904/1/1"]
            );
        }
    }
    #[test]
    fn accepts_utf8_bom_and_chart_sheets() {
        let mut total = 64;
        assert_eq!(
            bounded(&b"\xef\xbb\xbf<a/>"[..], &mut total, 64).unwrap(),
            "<a/>"
        );
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, xml) in [
            (
                "xl/workbook.xml",
                r#"<workbook xmlns:r="r"><sheets><sheet name="図" r:id="a"/><sheet name="表" r:id="b"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="a" Type="x/chartsheet" Target="chart.xml"/><Relationship Id="b" Type="x/worksheet" Target="one.xml"/></Relationships>"#,
            ),
            (
                "xl/one.xml",
                "<worksheet><sheetData><row><c><v>42</v></c></row></sheetData></worksheet>",
            ),
        ] {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(xml.as_bytes()).unwrap();
        }
        let sheets = parse(Cursor::new(z.finish().unwrap().into_inner())).unwrap();
        assert!(sheets[0].drawings && sheets[0].cells.is_empty());
        assert_eq!(sheets[1].text((0, 0)), "42");
    }
    #[test]
    fn rejects_invalid_input() {
        for bad in [
            r#"<row r="0"/>"#,
            r#"<dimension ref="A1:XFE1"/>"#,
            r#"<c r="XFE1"/>"#,
            r#"<c r="A1048577"/>"#,
            r#"<c r="AAAAAA1"/>"#,
            r#"<c t="s"><v>2</v></c>"#,
            r#"<mergeCell ref="B4:A3"/>"#,
            r#"<mergeCell ref="A1:B2"/><mergeCell ref="B2:C3"/>"#,
            r#"<col min="2" max="1"/>"#,
            "<sheetData>",
            "<!DOCTYPE a>",
        ] {
            assert!(parse(sample(bad, "")).is_err(), "{bad}");
        }
        assert!(parse(sample("", r#"TargetMode="External""#)).is_err());
        assert!(
            parse(Cursor::new(*b"ordinary text"))
                .err()
                .unwrap()
                .contains("xlsx")
        );
        assert!(
            parse(Cursor::new([208, 207, 17, 224, 161, 177, 26, 225]))
                .err()
                .unwrap()
                .contains("xls")
        );
        let mut b = Book {
            cells: LIMIT,
            ..Default::default()
        };
        assert!(
            b.sheet("<worksheet><c/></worksheet>", &mut Sheet::default())
                .is_err()
        );
    }
    #[test]
    fn actual_bytes_limit() {
        let mut total = 8;
        assert!(bounded(&b"12345"[..], &mut total, 4).is_err());
        assert_eq!(bounded(&b"1234"[..], &mut total, 4).unwrap(), "1234");
        assert!(bounded(&b"12345"[..], &mut total, 8).is_err());
    }
    #[test]
    fn excel_calendar() {
        for (v, fmt, want) in [
            ("1", "yyyy-mm-dd", "1900-01-01"),
            ("59", "yyyy-mm-dd", "1900-02-28"),
            ("60", "yyyy-mm-dd", "1900-02-29"),
            ("61", "yyyy-mm-dd", "1900-03-01"),
            (
                "25569",
                r#"yyyy"年"m"月"d"日" aaa aaaa"#,
                "1970年1月1日 木 木曜日",
            ),
            ("43585", "ggge年m月d日", "平成31年4月30日"),
            ("43586", "ggge年m月d日", "令和1年5月1日"),
            ("1.5", "[h]:mm:ss", "36:00:00"),
            ("0.75", "h:mm AM/PM", "6:00 PM"),
            ("45000.999999999942", "yyyy/m/d h:mm", "2023/3/16 0:00"),
            (
                "45000.999999999942",
                "yyyy/m/d h:mm AM/PM",
                "2023/3/16 12:00 AM",
            ),
            ("45000.999999999942", "yyyy/m/d", "2023/3/15"),
            ("45000.99965277778", "yyyy/m/d h:mm", "2023/3/15 23:59"),
            ("0.5", "hh:mm:ss", "12:00:00"),
            ("2958465", "yyyy/mm/dd", "9999/12/31"),
        ] {
            assert_eq!(display(v, fmt, true, false), want, "{v}");
        }
    }
    #[test]
    fn number_sections_and_safe_fallback() {
        let fmt = r##""¥"#,##0.00;[Red](#,##0.00);"-";"品名 "@ "##;
        for (s, want) in [
            ("12345.6", "¥12,345.60"),
            ("-1234", "(1,234.00)"),
            ("0", "-"),
        ] {
            assert_eq!(display(s, fmt, true, false), want)
        }
        assert_eq!(display("例", fmt, false, false), "品名 例 ");
        for (v, f, want) in [
            ("12", "0000", "0012"),
            ("0.145", "0%", "15%"),
            ("-0.145", "0%", "-15%"),
            ("0.285", "0%", "29%"),
            ("-0.285", "0%", "-29%"),
            ("1.005", "0.00", "1.01"),
            ("-1.005", "0.00", "-1.01"),
            ("1.004999", "0.00", "1.00"),
            ("0.325", ".000", ".325"),
            ("0.325", ".00", ".33"),
            ("0.5", "mm:ss.0", "00:00.0"),
            (
                "1234.5",
                r#"_ * #,##0.00_ ;_ * \-#,##0.00_ ;_ * "-"??_ ;_ @_ "#,
                " 1,234.50 ",
            ),
            (
                "-1234.5",
                r#"_ * #,##0.00_ ;_ * \-#,##0.00_ ;_ * "-"??_ ;_ @_ "#,
                " -1,234.50 ",
            ),
            (
                "0",
                r#"_ * #,##0.00_ ;_ * \-#,##0.00_ ;_ * "-"??_ ;_ @_ "#,
                " -   ",
            ),
            ("1234.56", "#,###", "1,235"),
            ("0", "#,###", ""),
            ("1234567", "#,###,##0", "1,234,567"),
            ("1234567", "###,###,###", "1,234,567"),
            ("0", "#,##0", "0"),
            ("0.5", "#,###.00", ".50"),
            ("0.123", "0.0%", "12.3%"),
            ("2.5", "0", "3"),
            ("123", "0.00E+00", "123"),
            ("10", "[>2]0%", "10"),
            ("12", "# ?/?", "12"),
            ("123.45", "???.??", "123.45"),
            ("42", "???", "42"),
            ("123.45", "???.00", "123.45"),
            ("12", "0.##", "12"),
            (
                "-12345",
                r#"_ * #,##0_ ;_ * \-#,##0_ ;_ * "-"_ ;_ @_ "#,
                " -12,345 ",
            ),
            ("0", r#"_ * #,##0_ ;_ * \-#,##0_ ;_ * "-"_ ;_ @_ "#, " - "),
            ("1234567", r#"#,##0,"千円""#, "1,235千円"),
            ("1234567890", r#"#,##0.0,,"百万円""#, "1,234.6百万円"),
            ("-1234567890", r#"#,##0.0,,"百万円""#, "-1,234.6百万円"),
            ("1250", "0.0,", "1.3"),
            ("-1250", "0.0,", "-1.3"),
            ("1249", "0,.0", "1.2"),
            ("5", "G/標準", "5"),
            ("-5", r#"General"名""#, "-5名"),
            ("0.30000000000000004", "", "0.3"),
            ("0.33333333333333331", "General", "0.333333333"),
            ("1234567890123456", "", "1234567890123456"),
            ("9.9999999999999995E-8", "", "1E-7"),
            ("3.12", "0.0\" 円\"", "3.1 円"),
        ] {
            assert_eq!(display(v, f, true, false), want, "{f}");
        }
    }
    #[test]
    fn hundred_thousand_rows() {
        use std::fmt::Write;
        let mut xml = String::from("<sheetData>");
        for i in 1..=100_000 {
            write!(xml, r#"<row r="{i}"><c r="A{i}"><v>{i}</v></c></row>"#).unwrap();
        }
        xml.push_str("</sheetData>");
        let input = sample(&xml, "");
        let start = std::time::Instant::now();
        let sheets = parse(input).unwrap();
        eprintln!("100k rows, parse only: {:?}", start.elapsed());
        assert_eq!(sheets[0].text((99999, 0)), "100000");
    }
}
