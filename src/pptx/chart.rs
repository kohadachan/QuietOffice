// Read only the label and number caches in the chart part. Never open a linked workbook.
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

#[derive(Default, Clone, Copy)]
struct Marker {
    show: Option<bool>,
    fill: Option<Option<u32>>,
    outline: Option<Option<u32>>,
}
#[derive(Default)]
struct Series {
    name: String,
    values: Vec<Option<f64>>,
    ink: Option<u32>,
    accent: u32,
    colors: HashMap<usize, Option<u32>>,
    marker: Marker,
    points: HashMap<usize, Marker>,
}

enum Paint {
    Series,
    Marker,
    Outline,
}
fn paint_target(path: &[String], line: bool) -> Option<Paint> {
    let mut p = path.iter().rev().map(String::as_str).peekable();
    let stroke = p.next_if_eq(&"ln").is_some();
    if p.next() != Some("spPr") {
        return None;
    }
    match p.next()? {
        "ser" | "dPt" if line == stroke => Some(Paint::Series),
        "marker" if line && matches!(p.next(), Some("ser" | "dPt")) => Some(if stroke {
            Paint::Outline
        } else {
            Paint::Marker
        }),
        _ => None,
    }
}
impl Series {
    fn marker_mut(&mut self, point: Option<usize>) -> &mut Marker {
        if let Some(i) = point {
            self.points.entry(i).or_default()
        } else {
            &mut self.marker
        }
    }
    fn set_paint(&mut self, target: Paint, point: Option<usize>, ink: Option<u32>) {
        match target {
            Paint::Series => {
                if let Some(i) = point {
                    self.colors.insert(i, ink);
                } else {
                    self.ink = ink;
                }
            }
            Paint::Marker => self.marker_mut(point).fill = Some(ink),
            Paint::Outline => self.marker_mut(point).outline = Some(ink),
        }
    }
    fn dot(&self, i: usize, small: bool) -> Option<u32> {
        let p = self.points.get(&i).copied().unwrap_or_default();
        let line = self.colors.get(&i).copied().unwrap_or(self.ink);
        if !p
            .show
            .or(self.marker.show)
            .unwrap_or(small && line.is_some())
        {
            return None;
        }
        // A marker-only series still has an automatic colour even with no line.
        p.fill
            .or(self.marker.fill)
            .unwrap_or(line.or(Some(self.accent)))
            .or_else(|| p.outline.or(self.marker.outline).flatten())
    }
}
#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Column,
    Bar,
    Line,
    Area,
    Pie,
}
struct Chart {
    kind: Kind,
    title: String,
    labels: Vec<String>,
    series: Vec<Series>,
    stacked: bool,
    percent: bool,
    legend: bool,
    markers: Option<bool>,
}
fn index(raw: &str) -> Res<usize> {
    raw.parse::<usize>()
        .ok()
        .filter(|&i| i < 512)
        .ok_or_else(|| LARGE.into())
}
fn parse(xml: &str, theme: &Palette) -> Res<Chart> {
    let mut chart = Chart {
        kind: Kind::Column,
        title: String::new(),
        labels: Vec::new(),
        series: Vec::new(),
        stacked: false,
        percent: false,
        legend: false,
        markers: None,
    };
    let mut found = false;
    let (mut title_present, mut auto_title) = (false, None);
    let mut idx = 0;
    let mut point_color = None;
    let mut paint = None;
    let mut cur = None;
    let mut value = String::new();
    let mut mac_dates = false;
    let mut category_format = String::new();
    let mut axis_format = String::new();
    let mut seen_category_axis = false;
    let mut numeric_categories = false;
    let mut first_level_read = false;
    walk(xml, "chartSpace", |n, p, e| {
        let inside = |tag: &str| p.iter().any(|k| k == tag);
        let last = p.last().map_or("", String::as_str);
        if inside("extLst") {
            return Ok(());
        }
        match (n, e) {
            ("date1904", Open(a)) if last == "chartSpace" => {
                mac_dates = a.get("val").is_empty() || a.yes("val")
            }
            ("numFmt", Open(a)) if matches!(last, "dateAx" | "catAx") && !seen_category_axis => {
                seen_category_axis = true;
                if !a.yes("sourceLinked") || category_format.is_empty() {
                    append_label(&mut axis_format, a.get("formatCode"))?;
                }
            }
            (_, Open(_)) if last == "plotArea" && n.ends_with("Chart") => {
                if found {
                    return Err(BAD.into());
                }
                found = true;
                chart.kind = match n {
                    "barChart" => Kind::Column,
                    "lineChart" => Kind::Line,
                    "areaChart" => Kind::Area,
                    "pieChart" => Kind::Pie,
                    _ => return Err(BAD.into()),
                };
            }
            ("barDir", Open(a)) if a.get("val") == "bar" => chart.kind = Kind::Bar,
            ("grouping", Open(a)) => {
                chart.percent = a.get("val") == "percentStacked";
                chart.stacked = chart.percent || a.get("val") == "stacked";
            }
            ("title", Open(_)) if last == "chart" => title_present = true,
            ("autoTitleDeleted", Open(a)) if last == "chart" => {
                auto_title = Some(matches!(a.get("val"), "0" | "false" | "off"))
            }
            ("legend", Open(_)) => chart.legend = true,
            ("marker", Open(a)) if last == "lineChart" => {
                chart.markers = Some(a.get("val").is_empty() || a.yes("val"));
            }
            ("p" | "br", Open(_)) if inside("title") && inside("rich") && !inside("plotArea") => {
                if n == "br" || !chart.title.is_empty() {
                    append_label(&mut chart.title, "\n")?;
                }
            }
            ("t" | "v", Text(s)) if inside("title") && !inside("plotArea") => {
                append_label(&mut chart.title, s)?
            }
            ("ser", Open(_)) if found && last.ends_with("Chart") => {
                if chart.series.len() >= 12 {
                    return Err(LARGE.into());
                }
                cur = Some(Series {
                    ink: Some(accent(theme, chart.series.len())),
                    accent: accent(theme, chart.series.len()),
                    ..Default::default()
                });
            }
            ("ser", Close) => {
                if let Some(s) = cur.take() {
                    chart.series.push(s);
                }
            }
            (_, event) if cur.is_some() => {
                let s = cur.as_mut().ok_or(BAD)?;
                match (n, event) {
                    ("numCache" | "numLit", Open(_))
                        if inside("cat") && chart.series.is_empty() =>
                    {
                        numeric_categories = true;
                    }
                    ("formatCode", Text(t)) if inside("cat") && chart.series.is_empty() => {
                        append_label(&mut category_format, t)?;
                    }
                    ("lvl", Close) if inside("multiLvlStrCache") => first_level_read = true,
                    ("pt", Open(a)) if inside("cat") || inside("val") => idx = index(a.get("idx"))?,
                    ("ptCount", Open(a)) if inside("val") => {
                        let len = a.get("val").parse::<usize>().map_err(|_| BAD)?;
                        if len > 512 {
                            return Err(LARGE.into());
                        }
                        s.values.resize(len, None);
                    }
                    ("idx", Open(a)) if last == "dPt" => point_color = Some(index(a.get("val"))?),
                    ("dPt", Close) => point_color = None,
                    ("marker", Open(_))
                        if chart.kind == Kind::Line && matches!(last, "ser" | "dPt") =>
                    {
                        s.marker_mut(point_color).show = Some(true);
                    }
                    ("symbol", Open(a)) if chart.kind == Kind::Line && last == "marker" => {
                        s.marker_mut(point_color).show = Some(a.get("val") != "none");
                    }
                    ("noFill", Open(_)) => {
                        if let Some(target) = paint_target(p, chart.kind == Kind::Line)
                            && (!inside("dPt") || point_color.is_some())
                        {
                            s.set_paint(target, point_color, None);
                        }
                    }
                    ("srgbClr" | "schemeClr" | "sysClr" | "prstClr", Open(a)) => {
                        paint = if last == "solidFill" {
                            paint_target(&p[..p.len() - 1], chart.kind == Kind::Line)
                                .zip(color(theme, n, a))
                        } else {
                            None
                        };
                    }
                    ("lum" | "lumMod" | "lumOff" | "shade" | "tint", Open(a)) => {
                        if let Some((_, c)) = &mut paint
                            && let Some(v) = percentage(a.get("val"))
                        {
                            *c = adjust(*c, n, v);
                        }
                    }
                    ("srgbClr" | "schemeClr" | "sysClr" | "prstClr", Close) => {
                        if let Some((target, c)) = paint.take()
                            && (!inside("dPt") || point_color.is_some())
                        {
                            s.set_paint(target, point_color, Some(c));
                        }
                    }
                    ("v" | "t", Text(t))
                        if p.windows(2).any(|pair| pair[0] == "ser" && pair[1] == "tx") =>
                    {
                        append_label(&mut s.name, t)?
                    }
                    ("v", Text(t))
                        if inside("cat")
                            && inside("pt")
                            && chart.series.is_empty()
                            && !first_level_read =>
                    {
                        if idx >= chart.labels.len() {
                            chart.labels.resize(idx + 1, String::new());
                        }
                        append_label(&mut chart.labels[idx], t)?;
                    }
                    ("v", Open(_)) => value.clear(),
                    ("v", Text(t)) if inside("val") => append_label(&mut value, t)?,
                    ("v", Close) if inside("val") && inside("pt") => {
                        if idx >= s.values.len() {
                            s.values.resize(idx + 1, None);
                        }
                        s.values[idx] = value
                            .trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.abs() <= 1e100);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    let count = chart
        .series
        .iter()
        .map(|s| s.values.len())
        .max()
        .unwrap_or(0);
    if count == 0
        || count * chart.series.len() > 512
        || chart
            .series
            .iter()
            .any(|s| s.values.iter().all(Option::is_none))
    {
        return Err(BAD.into());
    }
    if auto_title.unwrap_or(title_present)
        && chart.title.trim().is_empty()
        && let [series] = chart.series.as_slice()
    {
        chart.title.clone_from(&series.name);
    }
    chart.labels.resize(count, String::new());
    for s in &mut chart.series {
        s.values.resize(count, None);
        s.marker.show = s.marker.show.or(chart.markers);
    }
    let fmt = if axis_format.is_empty() {
        &category_format
    } else {
        &axis_format
    };
    for (i, t) in chart.labels.iter_mut().enumerate() {
        if t.is_empty() {
            *t = (i + 1).to_string();
        } else if numeric_categories && !fmt.is_empty() {
            *t = crate::xlsx::display(t, fmt, true, mac_dates);
        }
    }
    if chart.percent {
        for i in 0..count {
            let sum: f64 = chart
                .series
                .iter()
                .filter_map(|s| s.values[i])
                .map(f64::abs)
                .sum();
            if sum > 0. {
                for s in &mut chart.series {
                    if let Some(v) = &mut s.values[i] {
                        *v = *v / sum * 100.;
                    }
                }
            }
        }
    }
    Ok(chart)
}

pub(super) fn draw(xml: &str, frame: Bounds, theme: &Palette) -> Res<Vec<Shape>> {
    let chart = parse(xml, theme)?;
    let pie = chart.kind == Kind::Pie;
    let paint = |i| {
        chart.series[0]
            .colors
            .get(&i)
            .copied()
            .unwrap_or_else(|| chart.series[0].ink.map(|_| accent(theme, i)))
    };
    let mut out = vec![solid(frame, 0xffffff)];
    let mut b = frame;
    let size = (b.h * 0.049).min(b.w * 0.036).clamp(8., 18.);
    let pad = size * 0.8;
    b.x += pad;
    b.w -= 2. * pad;
    b.y += pad;
    b.h -= 2. * pad;
    if !chart.title.is_empty() {
        let extra = chart.title.matches('\n').take(2).count() as f64 * 1.6 * size;
        let height = 2.2 * size + extra.min(b.h * 0.16);
        let mut title = label(
            bounds(b.x, b.y, b.w, height),
            chart.title.clone(),
            size * 1.3,
        );
        title.fmt.style.font.bold = Some(true);
        out.push(title);
        b.y += height + size * 0.3;
        b.h -= height + size * 0.3;
    }
    let count = chart.labels.len();
    let series = chart.series.len();
    if pie || chart.legend || series > 1 {
        let entries = if pie { count } else { series };
        let cols = (b.w / (size * 6.)).floor().max(1.) as usize;
        let cols = cols.min(entries);
        let w = b.w / cols as f64;
        let h = 1.7 * size;
        b.h -= entries.div_ceil(cols) as f64 * h + pad;
        for i in 0..entries {
            let x = b.x + w * (i % cols) as f64;
            let y = b.y + b.h + pad + h * (i / cols) as f64;
            let (name, c) = if pie {
                (chart.labels[i].clone(), paint(i))
            } else {
                let s = &chart.series[i];
                (
                    if s.name.is_empty() {
                        format!("系列 {}", i + 1)
                    } else {
                        s.name.clone()
                    },
                    s.ink
                        .or_else(|| (0..count).find_map(|idx| s.dot(idx, false))),
                )
            };
            if let Some(c) = c {
                out.push(solid(
                    bounds(x + size * 0.3, y + size * 0.4, size * 0.9, size * 0.9),
                    c,
                ));
            }
            let mut text = label(bounds(x + 1.2 * size, y, w - 1.2 * size, h), name, size);
            text.fmt.style.align = Some(Align::Left);
            out.push(text);
        }
    }
    if b.h < 3. * size || b.w < 6. * size {
        return Err(BAD.into());
    }
    if pie {
        let data = &chart.series[0].values;
        let sum: f64 = data.iter().flatten().map(|v| v.abs()).sum();
        if sum <= 0. || series != 1 {
            return Err(BAD.into());
        }
        let r = b.h.min(b.w) * 0.5;
        let (cx, cy) = (b.x + b.w * 0.5, b.y + b.h * 0.5);
        let mut angle = -FRAC_PI_2;
        for (i, v) in data.iter().enumerate() {
            let sweep = v.unwrap_or(0.).abs() / sum * TAU;
            if sweep == 0. {
                continue;
            }
            let steps = (sweep * r.sqrt() * 2.).ceil().clamp(2., 192.) as usize;
            let mut points = vec![point(cx, cy)];
            for j in 0..=steps {
                let a = angle + sweep * j as f64 / steps as f64;
                points.push(point(cx + r * a.cos(), cy + r * a.sin()));
            }
            if let Some(c) = paint(i) {
                out.push(path(b, points, c, true));
            }
            angle += sweep;
        }
    } else {
        chart.plot(&mut out, b, size)?;
    }
    Ok(out)
}

impl Chart {
    fn plot(&self, out: &mut Vec<Shape>, mut b: Bounds, size: f64) -> Res<()> {
        let count = self.labels.len();
        let horizontal = self.kind == Kind::Bar;
        let bar = matches!(self.kind, Kind::Bar | Kind::Column);
        let (mut low, mut high) = (0f64, 0f64);
        let mut ranges = Vec::new();
        let mut bases = vec![[0.; 2]; count];
        for s in &self.series {
            let mut points = Vec::new();
            for (i, v) in s.values.iter().enumerate() {
                let Some(value) = v else {
                    points.push(None);
                    continue;
                };
                let prev = &mut bases[i][usize::from(*value < 0.)];
                let top = *prev + value;
                points.push(Some((*prev, top)));
                if self.stacked {
                    *prev = top;
                }
                low = low.min(top);
                high = high.max(top);
            }
            ranges.push(points);
        }
        if high == low {
            high = 1.;
        }
        let raw = (high - low) / 4.;
        let mag = 10f64.powf(raw.log10().floor());
        if !mag.is_normal() {
            return Err(BAD.into());
        }
        let step = [1., 2., 2.5, 5., 10.]
            .into_iter()
            .find(|m| m * mag >= raw)
            .unwrap_or(10.)
            * mag;
        let start = (low / step).floor() as i32;
        let end = (high / step).ceil() as i32;
        let span = (end - start) as f64 * step;
        let margin = size * if horizontal { 5.5 } else { 4. };
        b.x += margin;
        b.w -= margin + if horizontal { size * 1.6 } else { size * 0.5 };
        b.y += size * 0.8;
        b.h -= size * 2.9;
        if b.h < 2. * size || b.w < 3. * size || span <= 0. {
            return Err(BAD.into());
        }
        let pos = |v: f64| {
            let ratio = (v - start as f64 * step) / span;
            if horizontal {
                b.x + ratio * b.w
            } else {
                b.y + (1. - ratio) * b.h
            }
        };
        for tick in start..=end {
            let v = tick as f64 * step;
            let a = pos(v);
            let (grid, rect) = if horizontal {
                (
                    bounds(a, b.y, 1., b.h),
                    bounds(a - 2. * size, b.y + b.h, 4. * size, 2. * size),
                )
            } else {
                (
                    bounds(b.x, a, b.w, 1.),
                    bounds(b.x - margin, a - size, margin, 2. * size),
                )
            };
            out.push(solid(grid, if tick == 0 { 0x96a7bb } else { 0xe3e9ef }));
            let mut t = crate::xlsx::display(&v.to_string(), "", true, false);
            if self.percent {
                t.push('%');
            }
            out.push(label(rect, t, size));
        }
        let unit = if horizontal { b.h } else { b.w } / count as f64;
        let center = |i: usize| {
            if horizontal {
                b.y + b.h - (i as f64 + 0.5) * unit
            } else {
                b.x + (i as f64 + 0.5) * unit
            }
        };
        let every = ((size * if horizontal { 1.7 } else { 2.8 }) / unit)
            .ceil()
            .max(1.) as usize;
        for i in (0..count).step_by(every) {
            let at = center(i);
            let rect = if horizontal {
                bounds(b.x - margin, at - size, margin, 2. * size)
            } else {
                let w = (unit * every as f64).min(b.w);
                bounds(
                    (at - w * 0.5).clamp(b.x, (b.x + b.w - w).max(b.x)),
                    b.y + b.h,
                    w,
                    2. * size,
                )
            };
            out.push(label(rect, self.labels[i].clone(), size));
        }

        for (j, s) in self.series.iter().enumerate() {
            let data = &ranges[j];
            if bar {
                let slot = unit * 0.72;
                let width = if self.stacked {
                    slot
                } else {
                    slot / self.series.len() as f64
                };
                for (i, values) in data.iter().enumerate() {
                    let Some((base, v)) = values else {
                        continue;
                    };
                    let edge =
                        center(i) - slot * 0.5 + if self.stacked { 0. } else { j as f64 * width };
                    let (x, y) = (pos(*base), pos(*v));
                    let (a, len) = (x.min(y), (x - y).abs());
                    if len == 0. {
                        continue;
                    }
                    let r = if horizontal {
                        bounds(a, edge, len, width)
                    } else {
                        bounds(edge, a, width, len)
                    };
                    if let Some(ink) = s.colors.get(&i).copied().unwrap_or(s.ink) {
                        out.push(solid(r, ink));
                    }
                }
                continue;
            }
            // Missing cache entries split a line into distinct segments.
            let mut i = 0;
            while i < count {
                let begin = i;
                let mut line = Vec::new();
                let mut base = Vec::new();
                while let Some(Some((lo, hi))) = data.get(i) {
                    let (x, y) = (center(i), pos(*hi));
                    line.push(point(x, y));
                    base.push(point(x, pos(*lo)));
                    i += 1;
                }
                let area = self.kind == Kind::Area;
                if line.len() >= 2
                    && let Some(ink) = s.ink
                {
                    if area {
                        line.extend(base.into_iter().rev());
                    }
                    out.push(path(b, line, ink, area));
                }
                if i == begin + 1 || !area {
                    for (k, v) in data[begin..i].iter().enumerate() {
                        if let Some((_, hi)) = v
                            && let Some(ink) = s.dot(begin + k, i == begin + 1 || count <= 32)
                        {
                            let r = size * 0.21;
                            let mut dot = solid(
                                bounds(center(k + begin) - r, pos(*hi) - r, 2. * r, 2. * r),
                                ink,
                            );
                            dot.ellipse = true;
                            out.push(dot);
                        }
                    }
                }
                i += 1;
            }
        }
        Ok(())
    }
}
