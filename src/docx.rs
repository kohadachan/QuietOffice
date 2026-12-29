use crate::{
    LARGE,
    package::{Attr, Node::*, Package, walk},
    word::{Align, Anchor, CellFlow, Font, Format, Kind, MAX_TEXT, ParagraphStyle, Run, Word},
};
use std::{
    collections::HashMap,
    io::{Read, Seek},
};

fn heading(name: &str) -> Option<u8> {
    let lower = name.to_ascii_lowercase();
    if matches!(lower.as_str(), "title" | "表題") {
        return Some(1);
    }
    let level = lower
        .strip_prefix("heading")
        .or_else(|| lower.strip_prefix("見出し"))?;
    level.trim().parse().ok().filter(|n| (1..=9).contains(n))
}
fn outline(value: &str) -> Option<u8> {
    value.parse::<u8>().ok().filter(|n| *n < 9).map(|n| n + 1)
}

// Strict documents can store lengths with physical units. Convert to DIPs
// before applying the same limits as for twips and half-points.
fn measure(s: &str) -> Option<f64> {
    let (n, unit) = s.split_at_checked(s.len().checked_sub(2)?)?;
    let scale = match unit {
        "pt" => 96. / 72.,
        "in" => 96.,
        "cm" => 96. / 2.54,
        "mm" => 96. / 25.4,
        "pc" | "pi" => 16.,
        _ => return None,
    };
    if !n.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    Some(n.parse::<f64>().ok()? * scale)
}
fn twips(s: &str) -> Option<f64> {
    s.parse::<u32>()
        .ok()
        .map(|v| v as f64 / 15.)
        .or_else(|| measure(s))
        .filter(|&v| (0.0..=4000.).contains(&v))
}
fn run_property(font: &mut Font, name: &str, a: &Attr) {
    let v = a.get("val");
    let on = !matches!(v, "0" | "false" | "off" | "none");
    match name {
        "rFonts" => {
            let family = ["eastAsia", "ascii", "hAnsi"]
                .into_iter()
                .map(|key| a.get(key))
                .find(|s| !s.is_empty() && s.len() <= 256 && !s.contains(char::is_control));
            if let Some(name) = family {
                font.family = Some(name.into())
            }
        }
        "color" => {
            font.color = crate::xlsx::rgb(v);
            font.auto_color = v == "auto";
        }
        "b" => font.bold = Some(on),
        "i" => font.italic = Some(on),
        "u" => font.underline = Some(on),
        "strike" => font.strike = Some(on),
        "vanish" => font.hidden = Some(on),
        "sz" => {
            font.size = v.parse().ok().and_then(Font::half_points).or_else(|| {
                measure(v)
                    .filter(|&x| (4.0 / 3.0..=800.0 / 3.0).contains(&x))
                    .map(|v| v as f32)
            })
        }
        _ => {}
    }
}
fn paragraph_property(style: &mut ParagraphStyle, name: &str, a: &Attr) {
    match name {
        "shd" => {
            style.shading = crate::xlsx::rgb(a.get("fill"));
            style.auto_shading = a.get("fill") == "auto" || a.get("val") == "nil";
            if style.auto_shading {
                style.shading = None;
            }
        }
        "jc" => {
            style.align = match a.get("val") {
                "left" | "start" => Some(Align::Left),
                "center" => Some(Align::Center),
                "right" | "end" => Some(Align::Right),
                "both" | "distribute" => Some(Align::Justify),
                _ => None,
            }
        }
        "ind" => {
            style.left = twips(a.get("start"))
                .or_else(|| twips(a.get("left")))
                .or(style.left);
            style.right = twips(a.get("end"))
                .or_else(|| twips(a.get("right")))
                .or(style.right);
        }
        "spacing" => {
            style.before = twips(a.get("before")).or(style.before);
            style.after = twips(a.get("after")).or(style.after);
        }
        _ => {}
    }
}
#[derive(Default)]
struct Style {
    level: Option<u8>,
    list: bool,
    parent: String,
    format: ParagraphStyle,
}
#[derive(Default)]
struct Styles {
    map: HashMap<String, Style>,
    normal: String,
    defaults: ParagraphStyle,
}
impl Styles {
    fn resolve<'a>(&'a self, mut id: &'a str) -> Style {
        let mut result = Style {
            level: heading(id),
            list: id.eq_ignore_ascii_case("ListBullet"),
            ..Default::default()
        };
        for _ in 0..16 {
            let Some(s) = self.map.get(id) else { break };
            result.level = result.level.or(s.level);
            result.list |= s.list;
            result.format.inherit(s.format.clone());
            if s.parent.is_empty() {
                break;
            }
            id = &s.parent;
        }
        result
    }
}
fn styles(xml: &str) -> Result<Styles, String> {
    let mut styles = Styles::default();
    let mut id = String::new();
    let mut style = Style::default();
    walk(xml, "styles", |n, path, e| {
        if let Open(a) = e {
            let fmt = if path.iter().any(|s| s == "docDefaults") {
                &mut styles.defaults
            } else {
                &mut style.format
            };
            match path.last().map(String::as_str) {
                Some("pPr") => paragraph_property(fmt, n, a),
                Some("rPr") => run_property(&mut fmt.font, n, a),
                _ => {}
            }
        }
        match (n, e) {
            ("style", Open(a)) => {
                id = a.get("styleId").into();
                if id.len() > 512 {
                    return Err(LARGE.into());
                }
                if a.yes("default") && a.get("type") == "paragraph" {
                    styles.normal = id.clone()
                }
                style = Style {
                    level: heading(&id),
                    ..Default::default()
                };
            }
            ("name", Open(a)) => style.level = heading(a.get("val")).or(style.level),
            ("outlineLvl", Open(a)) => style.level = outline(a.get("val")),
            ("basedOn", Open(a)) => style.parent = a.get("val").into(),
            ("numId", Open(a)) => style.list = a.get("val") != "0",
            ("style", Close) => {
                if styles.map.len() > 8192 || style.parent.len() > 512 {
                    return Err(LARGE.into());
                }
                styles
                    .map
                    .insert(std::mem::take(&mut id), std::mem::take(&mut style));
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(styles)
}

struct Image {
    crop: [f32; 4],
    transparency: f32,
    anchor: Option<Anchor>,
    id: Option<usize>,
    size: Option<(f64, f64)>,
}
impl Image {
    fn emit(
        &self,
        doc: &mut Word,
        style: &ParagraphStyle,
        br: &mut (bool, bool),
    ) -> Result<(), String> {
        let (new_page, new_column) = std::mem::take(br);
        let position = Format {
            new_page,
            new_column,
            ..Default::default()
        };
        if let Some(i) = self.id {
            let fmt = Format {
                style: style.clone(),
                image: self.size,
                crop: self.crop,
                image_transparency: self.transparency,
                anchor: self.anchor.map(Box::new),
                ..position
            };
            doc.formatted(Kind::Image(i), vec!["[画像]".into()], vec![fmt])
        } else {
            doc.formatted(
                Kind::Notice,
                vec!["[画像・図形（未表示）]".into()],
                vec![position],
            )
        }
    }
}
#[derive(Default)]
struct Paragraph {
    text: String,
    heading: Option<u8>,
    list: bool,
    indent: usize,
    images: Vec<Image>,
    fmt: Format,
    run: Font,
    run_start: usize,
    measured: usize,
    units: u32,
}
impl Paragraph {
    fn end_run(&mut self) {
        if self.run == Font::default()
            || self.run_start >= self.text.len()
            || self.run_start < self.measured
        {
            return;
        }
        self.units += self.text[self.measured..self.run_start]
            .encode_utf16()
            .count() as u32;
        let len = self.text[self.run_start..].encode_utf16().count() as u32;
        self.fmt.runs.push(Run {
            start: self.units,
            len,
            font: self.run.clone(),
        });
        self.units += len;
        self.measured = self.text.len();
    }
    fn finish(mut self, doc: &mut Word, cell: Option<&mut Cell>) -> Result<(), String> {
        if self.list {
            let prefix = format!("{}• ", "　".repeat(self.indent.min(8)));
            self.fmt.shift(prefix.encode_utf16().count() as u32);
            self.text.insert_str(0, &prefix);
        }
        let style = self.fmt.style.clone();
        let mut br = (self.fmt.new_page, self.fmt.new_column);
        // A floating drawing occupies space from the start of its anchor paragraph.
        for image in self.images.iter().filter(|i| i.anchor.is_some()) {
            image.emit(doc, &style, &mut br)?;
        }
        (self.fmt.new_page, self.fmt.new_column) = br;
        if !self.text.is_empty() {
            br = (false, false);
        }
        if let Some(cell) = cell {
            let len = self.text.encode_utf16().count() as u32;
            if !cell.text.is_empty() {
                // Keep a single fill only if all paragraphs agree. Explicit
                // cell backgrounds remain independent of paragraph shading.
                if cell.fmt.style.shading != style.shading {
                    cell.fmt.style.shading = None;
                }
                cell.text.push('\n');
                cell.units += 1
            }
            if cell.units == 0 {
                // A picture-only paragraph consumes its own break when emitted.
                if !self.text.is_empty() || self.images.is_empty() {
                    cell.fmt.new_page |= self.fmt.new_page;
                    cell.fmt.new_column |= self.fmt.new_column;
                }
                cell.fmt.style = style.clone();
            } else if len > 0 && cell.fmt.style.font != style.font {
                // The cell uses one layout. Scope paragraph fonts to their text
                // ranges, with the more specific run formatting applied last.
                let prior = std::mem::take(&mut cell.fmt.style.font);
                if prior != Font::default() {
                    cell.fmt.runs.insert(
                        0,
                        Run {
                            start: 0,
                            len: cell.units - 1,
                            font: prior,
                        },
                    );
                }
                if style.font != Font::default() {
                    cell.fmt.runs.push(Run {
                        start: cell.units,
                        len,
                        font: style.font.clone(),
                    });
                }
            }
            self.fmt.shift(cell.units);
            cell.units += len;
            cell.text.push_str(&self.text);
            cell.fmt.runs.extend(self.fmt.runs);
            if cell.text.len() > 65536 {
                return Err(LARGE.into());
            }
        } else if !self.text.is_empty() || self.images.is_empty() {
            doc.formatted(
                self.heading.map_or(Kind::Paragraph, Kind::Heading),
                vec![self.text],
                vec![self.fmt],
            )?;
        }
        for image in self.images.iter().filter(|i| i.anchor.is_none()) {
            image.emit(doc, &style, &mut br)?;
        }
        Ok(())
    }
}
#[derive(Default)]
struct Cell {
    text: String,
    units: u32,
    fmt: Format,
}
pub(crate) fn parse<R: Read + Seek>(
    mut pkg: Package<R>,
    main: &str,
    xml: &str,
) -> Result<Word, String> {
    let mut doc = Word::default();
    doc.pictures.expected = pkg.image_count();
    let links = pkg.links(main)?;
    let styles = if let Some((_, path)) = links.values().find(|(k, _)| k == "styles") {
        pkg.part(path)
            .and_then(|xml| styles(&xml))
            .unwrap_or_else(|_| {
                doc.omitted = true;
                Styles::default()
            })
    } else {
        Styles::default()
    };
    let normal = styles.resolve(&styles.normal);
    let mut explicit_style = false;
    let mut box_run = Font::default();
    let mut box_hidden = normal.format.font.hidden;
    let mut extent = None;
    let mut group_scales = Vec::<(f64, f64)>::new();
    let mut group_extent = None;
    let mut pic_start = 0;
    let size = |a: &Attr| {
        a.get("cx")
            .parse::<u32>()
            .ok()
            .zip(a.get("cy").parse::<u32>().ok())
            .filter(|(x, y)| *x > 0 && *y > 0)
            .map(|(x, y)| (x as f64 / 9525., y as f64 / 9525.))
    };
    let mut formats = Vec::new();
    let mut grid = Vec::new();
    let mut col = 0;
    let mut span = 1;
    let mut pictures = HashMap::new();
    let mut p = Paragraph::default();
    let mut row = Vec::new();
    let mut row_start = 0;
    let mut cell: Option<Cell> = None;
    let mut body = false;
    let mut drawing = false;
    let mut anchor = None;
    let mut image_start = 0;
    let mut section_end = false;
    let mut explicit_columns = 0;
    let emu = |s: &str| s.parse::<i32>().ok().map(|n| n as f64 / 9525.);
    let dist = |s: &str| emu(s).unwrap_or(0.).clamp(0., 360.);
    let mut in_p = false;
    let mut fields = Vec::<(String, usize)>::new();
    let mut nested = 0;
    let mut ignored = None;
    let mut total = 0;
    walk(xml, "document", |name, path, event| {
        if let Some(depth) = ignored {
            if matches!(event, Close) && path.len() == depth {
                ignored = None
            }
            return Ok(());
        }
        if name == "rt" && matches!(event, Open(_)) && path.last().is_some_and(|n| n == "ruby") {
            // Retain rubyBase in document order for layout, search and copy.
            ignored = Some(path.len() + 1);
            return Ok(());
        }
        if matches!(event, Open(_))
            && matches!(
                name,
                "del"
                    | "moveFrom"
                    | "Fallback"
                    | "pPrChange"
                    | "sectPrChange"
                    | "tcPrChange"
                    | "trPrChange"
                    | "tblPrChange"
                    | "tblGridChange"
                    | "rPrChange"
                    | "object"
                    | "altChunk"
                    | "oMath"
                    | "oMathPara"
            )
        {
            if matches!(
                name,
                "object" | "altChunk" | "oMath" | "oMathPara" | "Fallback"
            ) {
                doc.omitted = true
            }
            ignored = Some(path.len() + 1);
            return Ok(());
        }
        if !path.iter().any(|n| n == "body") {
            if name == "body" && matches!(event, Open(_)) {
                body = true
            }
            return Ok(());
        }
        let in_box = in_p && path.iter().any(|s| s == "txbxContent");
        // Resolve direct formatting, character style and paragraph defaults
        // before adding any text, break or image to the searchable document.
        if in_p
            && matches!(event, Open(_))
            && name != "rPr"
            && path.last().is_some_and(|s| s == "r")
        {
            let hidden = if in_box {
                box_run.hidden.or(box_hidden)
            } else {
                p.run.hidden.or(p.fmt.style.font.hidden).or({
                    if explicit_style {
                        None
                    } else {
                        normal.format.font.hidden
                    }
                })
            };
            if hidden.or(styles.defaults.font.hidden) == Some(true) {
                ignored = Some(path.len() + 1);
                return Ok(());
            }
        }
        if in_p {
            let field = match (name, &event) {
                ("fldChar", Open(a)) => a.get("fldCharType"),
                ("fldSimple", Open(_)) => "begin",
                ("fldSimple", Close) => "end",
                _ => "",
            };
            match field {
                "begin" => {
                    if fields.len() >= 64 {
                        return Err(LARGE.into());
                    }
                    let code = match &event {
                        Open(a) if name == "fldSimple" => a.get("instr"),
                        _ => "",
                    };
                    fields.push((code.to_string(), p.text.len()));
                }
                "separate" => {
                    if let Some((code, _)) = fields.last_mut() {
                        code.clear();
                    }
                }
                "end" => {
                    if let Some((code, pos)) = fields.pop()
                        && p.text.len() == pos
                        && let Some(text) = crate::word::equation_base(&code, &mut doc.omitted)
                    {
                        total += text.len();
                        p.text.push_str(text);
                    }
                }
                _ => {}
            }
            if let ("instrText", Text(text)) = (name, &event)
                && let Some((code, _)) = fields.last_mut()
                && code.len() < 4096
            {
                code.push_str(text);
            }
        }
        // Preserve the text of embedded boxes in reading order, but keep
        // their paragraph, list, section and run properties local to the box.
        if name == "txbxContent" && in_p && matches!(event, Open(_)) {
            p.end_run();
            doc.omitted = true;
            return Ok(());
        }
        if in_box {
            match (name, event) {
                ("p", Open(_)) => {
                    box_hidden = normal.format.font.hidden;
                    if !p.text.is_empty() && !p.text.ends_with('\n') {
                        p.text.push('\n');
                    }
                }
                ("pStyle", Open(a)) => box_hidden = styles.resolve(a.get("val")).format.font.hidden,
                ("r", Open(_)) => box_run = Font::default(),
                ("rStyle", Open(a)) => box_run.inherit(styles.resolve(a.get("val")).format.font),
                ("vanish", Open(a)) => run_property(&mut box_run, name, a),
                ("t", Text(s)) => {
                    total += s.len();
                    p.text.push_str(s);
                }
                ("tab", Open(_)) if path.last().is_some_and(|n| n == "r") => p.text.push('\t'),
                ("noBreakHyphen", Open(_)) => p.text.push('‑'),
                ("br" | "cr", Open(_)) | ("p", Close) => p.text.push('\n'),
                ("txbxContent", Close) => p.run_start = p.text.len(),
                _ => {}
            }
            if total > MAX_TEXT || p.text.len() > 65536 {
                return Err(LARGE.into());
            }
            return Ok(());
        }
        match (name, event) {
            ("sectPr", Open(_)) if in_p && nested == 0 => section_end = true,
            ("type", Open(a)) if path.last().is_some_and(|s| s == "sectPr") => {
                doc.page.continuous = a.get("val") == "continuous"
            }
            ("cols", Open(a)) if path.last().is_some_and(|s| s == "sectPr") => {
                explicit_columns = 0;
                doc.page.columns = a.get("num").parse().unwrap_or(1);
                doc.page.column_gap = twips(a.get("space")).unwrap_or(doc.page.column_gap);
            }
            ("col", Open(a)) if path.last().is_some_and(|s| s == "cols") => {
                explicit_columns += 1;
                doc.page.columns = doc.page.columns.max(explicit_columns);
                doc.page.column_gap = twips(a.get("space")).unwrap_or(doc.page.column_gap);
            }
            ("textDirection", Open(a)) => {
                // Strict values name the stacking direction of the lines.
                // For example, rl corresponds to tbRl and tb to lrTb.
                let flow = match a.get("val") {
                    "tbRl" | "tbRlV" | "rl" | "rlV" => CellFlow::DownThenLeft,
                    "btLr" | "lr" => CellFlow::UpThenRight,
                    "tbLrV" | "lrV" => CellFlow::DownThenRight,
                    _ => CellFlow::Horizontal,
                };
                match path.last().map(String::as_str) {
                    Some("sectPr") => doc.page.vertical = flow == CellFlow::DownThenLeft,
                    Some("tcPr") if nested == 1 => {
                        if let Some(c) = &mut cell {
                            c.fmt.cell_flow = flow;
                        }
                    }
                    _ => {}
                }
            }
            ("pgSz", Open(a)) if path.last().is_some_and(|s| s == "sectPr") => {
                if let Some(w) = twips(a.get("w")).filter(|w| *w >= 200.) {
                    doc.page.width = w
                }
                if let Some(h) = twips(a.get("h")).filter(|h| *h >= 200.) {
                    doc.page.height = h
                }
            }
            ("pgMar", Open(a)) if path.last().is_some_and(|s| s == "sectPr") => {
                doc.page.left = twips(a.get("left")).unwrap_or(doc.page.left);
                doc.page.right = twips(a.get("right")).unwrap_or(doc.page.right);
                doc.page.top = twips(a.get("top")).unwrap_or(doc.page.top);
                doc.page.bottom = twips(a.get("bottom")).unwrap_or(doc.page.bottom);
            }
            ("tbl", Open(_)) => {
                nested += 1;
                if nested > 1 {
                    doc.omitted = true
                } else {
                    grid.clear()
                }
            }
            ("tbl", Close) => nested -= 1,
            ("gridCol", Open(a)) if nested == 1 => {
                if grid.len() >= 128 {
                    return Err(LARGE.into());
                }
                grid.push(twips(a.get("w")).unwrap_or(0.))
            }
            ("tr", Open(_)) if nested == 1 => {
                row_start = doc.rows.len();
                row.clear();
                formats.clear();
                col = 0
            }
            ("tc", Open(_)) if nested == 1 => {
                cell = Some(Cell::default());
                span = 1
            }
            ("gridSpan", Open(a)) if nested == 1 => {
                span = a.get("val").parse::<usize>().unwrap_or(1).clamp(1, 128)
            }
            ("tcW", Open(a)) if nested == 1 && a.get("type") == "dxa" => {
                if let Some(c) = &mut cell {
                    c.fmt.width = twips(a.get("w")).unwrap_or(0.)
                }
            }
            ("shd", Open(a)) if nested == 1 && path.last().is_some_and(|s| s == "tcPr") => {
                if let Some(c) = &mut cell {
                    c.fmt.fill = crate::xlsx::rgb(a.get("fill"));
                }
            }
            ("tc", Close) if nested == 1 => {
                if row.len() >= 128 {
                    return Err(LARGE.into());
                }
                let mut c = cell.take().unwrap_or_default();
                if let Some(cols) = grid.get(col..col + span)
                    && cols.iter().all(|v| *v > 0.)
                {
                    c.fmt.width = cols.iter().sum()
                }
                col += span;
                row.push(c.text);
                formats.push(c.fmt)
            }
            ("tr", Close) if nested == 1 => {
                for attachment in &mut doc.rows[row_start..] {
                    attachment.formats[0].table_attachment =
                        matches!(attachment.kind, Kind::Image(_) | Kind::Notice);
                }
                if let Some(first) = formats.first_mut()
                    && let Some(image) = doc.rows.get_mut(row_start)
                {
                    image.formats[0].take_break_from(first);
                }
                doc.formatted(
                    Kind::Table,
                    std::mem::take(&mut row),
                    std::mem::take(&mut formats),
                )?;
            }
            ("p", Open(_)) if !in_p => {
                in_p = true;
                p = Paragraph::default();
                explicit_style = false;
            }
            ("p", Open(_)) => {
                p.text.push('\n');
                doc.omitted = true;
            }
            ("p", Close) if !path[..path.len() - 1].iter().any(|n| n == "p") => {
                if !explicit_style {
                    p.fmt.style.inherit(normal.format.clone())
                }
                p.fmt.style.inherit(styles.defaults.clone());
                std::mem::take(&mut p).finish(&mut doc, cell.as_mut())?;
                if std::mem::take(&mut section_end) {
                    if doc.sections.len() >= 4096 {
                        return Err(LARGE.into());
                    }
                    doc.sections
                        .push((doc.rows.len(), std::mem::take(&mut doc.page)));
                }
                in_p = false;
            }
            ("pStyle", Open(a)) => {
                explicit_style = true;
                let style = styles.resolve(a.get("val"));
                p.heading = style.level;
                p.list = style.list;
                p.fmt.style.inherit(style.format);
            }
            ("r", Open(_)) if in_p => {
                p.run = Font::default();
                p.run_start = p.text.len()
            }
            ("r", Close) if in_p => p.end_run(),
            ("rStyle", Open(a)) => p.run.inherit(styles.resolve(a.get("val")).format.font),
            ("pageBreakBefore", Open(a)) => {
                p.fmt.new_page |= !matches!(a.get("val"), "false" | "0" | "off")
            }
            ("br", Open(a)) if matches!(a.get("type"), "page" | "column") && in_p => {
                let page = a.get("type") == "page";
                if p.text.is_empty() && p.images.is_empty() {
                    p.fmt.new_page |= page;
                    p.fmt.new_column = !page;
                } else {
                    p.end_run();
                    if !explicit_style {
                        p.fmt.style.inherit(normal.format.clone())
                    }
                    p.fmt.style.inherit(styles.defaults.clone());
                    let mut tail = Paragraph {
                        heading: p.heading,
                        run: p.run.clone(),
                        ..Default::default()
                    };
                    tail.fmt.style = p.fmt.style.clone();
                    tail.fmt.new_page = page;
                    tail.fmt.new_column = !page;
                    std::mem::replace(&mut p, tail).finish(&mut doc, cell.as_mut())?;
                }
            }
            ("extent", Open(a)) if drawing => extent = size(a),
            ("wgp" | "grpSp" | "wpc" | "lockedCanvas", Open(_)) if drawing => {
                // Group members flow independently. Scale their own frames,
                // never stretch all the children to the enclosing wp:extent.
                group_extent = if group_scales.is_empty() {
                    extent
                } else {
                    None
                };
                group_scales.push(group_scales.last().copied().unwrap_or((1., 1.)));
                doc.omitted = true;
            }
            ("wgp" | "grpSp" | "wpc" | "lockedCanvas", Close) if drawing => {
                group_scales.pop();
            }
            ("pic", Open(_)) if drawing => pic_start = p.images.len(),
            ("ext" | "chExt", Open(a))
                if drawing
                    && !group_scales.is_empty()
                    && path.last().is_some_and(|e| e == "xfrm") =>
            {
                let scale = group_scales.last_mut().unwrap();
                if let Some((x, y)) = size(a) {
                    if path.iter().rev().nth(1).is_some_and(|e| e == "grpSpPr") {
                        if name == "ext" {
                            group_extent.get_or_insert((x, y));
                        } else if let Some((w, h)) = group_extent {
                            scale.0 *= w / x;
                            scale.1 *= h / y;
                        }
                    } else if name == "ext"
                        && path.iter().any(|n| n == "pic")
                        && p.images.len() > pic_start
                        && let Some(pic) = p.images.last_mut()
                    {
                        let (w, h) = (x * scale.0, y * scale.1);
                        if (0.01..=1e6).contains(&w) && (0.01..=1e6).contains(&h) {
                            pic.size = Some((w, h));
                        }
                    }
                }
            }
            ("outlineLvl", Open(a)) => p.heading = outline(a.get("val")),
            ("numId", Open(a)) => p.list = a.get("val") != "0",
            ("ilvl", Open(a)) => p.indent = a.get("val").parse().unwrap_or(0),
            ("t", Text(s)) if in_p => {
                total += s.len();
                p.text.push_str(s)
            }
            ("tab", Open(_)) if in_p && path.last().is_some_and(|n| n == "r") => p.text.push('\t'),
            ("br" | "cr", Open(_)) if in_p => p.text.push('\n'),
            ("noBreakHyphen", Open(_)) => p.text.push('‑'),
            ("drawing" | "pict", Open(_)) => {
                drawing = true;
                extent = None;
                anchor = None;
                image_start = p.images.len();
            }
            ("anchor", Open(a)) if drawing => {
                anchor = Some(Anchor {
                    above: dist(a.get("distT")),
                    below: dist(a.get("distB")),
                    left: dist(a.get("distL")),
                    right: dist(a.get("distR")),
                    ..Default::default()
                });
            }
            ("positionH", Open(a)) => {
                if let Some(f) = &mut anchor {
                    f.from_page = a.get("relativeFrom") == "page";
                }
            }
            ("align" | "posOffset", Text(t))
                if path.iter().rev().nth(1).is_some_and(|s| s == "positionH") =>
            {
                if let Some(f) = &mut anchor {
                    if name == "posOffset" {
                        f.offset = emu(t.trim())
                    } else {
                        f.align = match t.trim() {
                            "left" | "inside" => Some(Align::Left),
                            "right" | "outside" => Some(Align::Right),
                            "center" => Some(Align::Center),
                            _ => None,
                        }
                    }
                }
            }
            ("wrapSquare" | "wrapTight" | "wrapThrough" | "wrapTopAndBottom", Open(a))
                if drawing =>
            {
                if let Some(f) = &mut anchor {
                    f.square = name != "wrapTopAndBottom";
                    if !a.get("distT").is_empty() {
                        f.above = dist(a.get("distT"));
                    }
                    if !a.get("distB").is_empty() {
                        f.below = dist(a.get("distB"));
                    }
                    f.text_side = match a.get("wrapText") {
                        "left" => Some(Align::Left),
                        "right" => Some(Align::Right),
                        _ => None,
                    };
                    if !a.get("distL").is_empty() {
                        f.left = dist(a.get("distL"));
                    }
                    if !a.get("distR").is_empty() {
                        f.right = dist(a.get("distR"));
                    }
                }
            }
            ("alphaModFix", Open(a))
                if drawing
                    && p.images.len() > image_start
                    && path.last().is_some_and(|s| s == "blip") =>
            {
                if let Some(image) = p.images.last_mut() {
                    a.image_alpha(&mut image.transparency);
                }
            }
            ("srcRect", Open(a))
                if drawing
                    && p.images.len() > image_start
                    && path.last().is_some_and(|s| s == "blipFill") =>
            {
                if let Some(image) = p.images.last_mut() {
                    image.crop = a.crop();
                }
            }
            ("blip" | "imagedata", Open(a)) if drawing => {
                let id = if name == "blip" {
                    a.get("embed")
                } else {
                    a.rel_id()
                };
                let image = links
                    .get(id)
                    .filter(|(k, _)| k == "image")
                    .and_then(|(_, path)| {
                        if pictures.len() >= 256 {
                            return None;
                        }
                        *pictures.entry(path.clone()).or_insert_with(|| {
                            pkg.image(path).ok().and_then(|d| doc.pictures.add(&d))
                        })
                    });
                p.images.push(Image {
                    anchor: None,
                    id: image,
                    size: if group_scales.is_empty() {
                        extent
                    } else {
                        None
                    },
                    crop: [0.; 4],
                    transparency: 0.,
                });
                if p.images.len() > 1024 {
                    return Err(LARGE.into());
                }
            }
            ("drawing" | "pict", Close) => {
                if p.images.len() <= image_start {
                    doc.omitted = true
                }
                for image in p.images.iter_mut().skip(image_start) {
                    image.anchor = anchor;
                }
                anchor = None;
                drawing = false;
            }
            (
                "headerReference" | "footerReference" | "commentReference" | "footnoteReference"
                | "endnoteReference" | "sym" | "chart" | "relIds" | "subDoc",
                Open(_),
            ) => doc.omitted = true,
            (_, Open(a)) if in_p && path.last().is_some_and(|n| n == "rPr") => {
                run_property(&mut p.run, name, a)
            }
            (_, Open(a)) if in_p && path.last().is_some_and(|n| n == "pPr") => {
                paragraph_property(&mut p.fmt.style, name, a)
            }
            _ => {}
        }
        if total > MAX_TEXT || p.text.len() > 65536 {
            return Err(LARGE.into());
        }
        Ok(())
    })?;
    if !body {
        return Err("docx の本文が見つかりません".into());
    }
    Ok(doc)
}
