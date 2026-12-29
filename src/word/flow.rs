use super::*;
use windows::core::Result as WinResult;

// Inline distance runs along a text line. Block distance runs down the page
// for horizontal text, or from the right edge to the left for Japanese text.
#[derive(Clone, Copy)]
struct Side {
    end: f64,
    inset: f64,
    span: f64,
}
struct VerticalTable {
    width: f64,
    used: f64,
}
struct Flow {
    page: Page,
    page_y: f64,
    start: f64,
    column: usize,
    pen: f64,
    deepest: f64,
    side: Option<Side>,
    table: Option<VerticalTable>,
    width: f64,
    pieces: Vec<Piece>,
    breaks: Vec<f64>,
}

impl Page {
    fn normalize(&mut self) {
        if self.left + self.right > self.width - 160. {
            self.left = PAD;
            self.right = PAD;
        }
        if self.height == 0. && (self.columns > 1 || self.vertical) {
            self.height = 1122.;
        }
        if self.height > 0. && self.top + self.bottom > self.height - 120. {
            self.top = PAD;
            self.bottom = PAD;
        }
        self.columns = self.columns.clamp(1, 3);
        let inline = if self.vertical {
            self.height - self.top - self.bottom
        } else {
            self.width - self.left - self.right
        };
        self.column_gap = self
            .column_gap
            .clamp(0., (inline / (self.columns as f64) - 48.).max(0.));
    }
}

impl Flow {
    fn new(page: Page) -> Self {
        Self {
            page,
            page_y: 0.,
            start: page.top,
            column: 0,
            pen: 0.,
            deepest: 0.,
            side: None,
            table: None,
            width: page.width,
            pieces: Vec::new(),
            breaks: Vec::new(),
        }
    }
    fn lane(&self) -> f64 {
        let p = self.page;
        let span = if p.vertical {
            p.height - p.top - p.bottom
        } else {
            p.width - p.left - p.right
        };
        (span + p.column_gap) / p.columns as f64 - p.column_gap
    }
    fn limit(&self) -> f64 {
        if self.page.vertical {
            self.page.width - self.page.left - self.page.right
        } else if self.page.height == 0. {
            f64::INFINITY
        } else {
            self.page_y + self.page.height - self.page.bottom - self.start
        }
    }
    fn bottom(&self) -> f64 {
        (self.page_y + self.page.height).max(self.deepest + self.page.bottom)
    }
    fn advance(&mut self, page_break: bool) {
        if !page_break && self.column + 1 < self.page.columns {
            self.column += 1;
        } else {
            let end = self.bottom();
            self.breaks.push(end);
            self.page_y = end + GAP;
            self.start = self.page_y + self.page.top;
            self.column = 0;
            self.deepest = self.start;
        }
        self.pen = 0.;
        self.side = None;
        self.table = None;
    }
    fn section(&mut self, p: Page) {
        if !self.pieces.is_empty() {
            if p.continuous
                && !self.page.vertical
                && !p.vertical
                && self.page.width == p.width
                && (p.height == 0. || self.deepest + 48. <= self.page_y + p.height - p.bottom)
            {
                self.start = self.deepest;
                self.column = 0;
                self.pen = 0.;
                self.side = None;
            } else {
                self.advance(true);
                self.start = self.page_y + p.top;
                self.deepest = self.start;
            }
        } else {
            self.start = p.top
        }
        self.page = p;
        self.width = self.width.max(p.width);
    }
    fn clear_side(&mut self) {
        if let Some(side) = self.side.take() {
            self.pen = self.pen.max(side.end);
        }
    }
    fn room(&mut self, amount: f64) {
        // A continuous section may begin partway down the page. If the
        // block cannot fit in any of its columns, start on a fresh page.
        if !self.page.vertical && self.start > self.page_y + self.page.top && amount > self.limit()
        {
            self.advance(true)
        } else if self.pen > 0. && self.pen + amount > self.limit() {
            self.advance(false)
        }
    }
    fn place(&mut self, row: usize, inset: f64, span: f64, depth: f64) -> Piece {
        let pos = self.column as f64 * (self.lane() + self.page.column_gap) + inset;
        let (x, y, width, height) = if self.page.vertical {
            (
                self.page.width - self.page.right - self.pen - depth,
                self.start + pos,
                depth,
                span,
            )
        } else {
            (self.page.left + pos, self.start + self.pen, span, depth)
        };
        let x = x.max(0.);
        self.deepest = self.deepest.max(y + height);
        self.width = self.width.max(x + width + self.page.right);
        Piece {
            row,
            x,
            y,
            width,
            height,
            ..Default::default()
        }
    }
    fn push(&mut self, piece: Piece) -> WinResult<()> {
        if self.pieces.len() >= 100_000 || self.deepest > 250_000_000. {
            return Err(windows::Win32::Foundation::E_BOUNDS.into());
        }
        self.pieces.push(piece);
        Ok(())
    }
    fn picture(&mut self, i: usize, row: &mut Row, picture: &Picture) -> WinResult<()> {
        self.clear_side();
        let lane = self.lane();
        let f = &mut row.formats[0];
        let (w, h) = f.image.unwrap_or_else(|| picture.size());
        let (span, depth) = if self.page.vertical { (h, w) } else { (w, h) };
        let page_depth = if self.page.vertical || self.page.height == 0. {
            self.limit()
        } else {
            self.page.height - self.page.top - self.page.bottom
        };
        let scale = 1f64
            .min(lane / span)
            .min(page_depth.clamp(1., 1600.) / depth);
        let (span, depth) = (span * scale, depth * scale);
        f.image = Some((w * scale, h * scale));
        let a = f.anchor.as_deref().copied().unwrap_or_default();
        let align = a.align.or(f.style.align);
        let offset = if self.page.vertical { None } else { a.offset };
        let room = (lane - span).max(0.);
        let x = if let Some(x) = offset {
            (x - if a.from_page {
                self.page.left + self.column as f64 * (lane + self.page.column_gap)
            } else {
                0.
            })
            .clamp(0., room)
        } else {
            match align {
                Some(Align::Right) => (room - f.style.right.unwrap_or(0.)).max(0.),
                Some(Align::Center) => room / 2.,
                _ if f.anchor.is_some() => 0.,
                Some(Align::Left | Align::Justify) => f.left().min(room),
                None => room / 2.,
            }
        };
        f.x = x;
        let top = if f.anchor.is_some() { a.above } else { f.top() };
        let bottom = if f.anchor.is_some() {
            a.below
        } else {
            f.style.after.unwrap_or(5.).min(360.)
        };
        let total = top + depth + bottom;
        self.room(total);
        self.pen += top;
        let piece = self.place(i, x, span, depth);
        row.width = lane;
        row.height = total;
        self.push(piece)?;
        let l = x - a.left;
        let r = room - x - a.right;
        let use_left = match a.text_side {
            Some(Align::Left) => true,
            Some(Align::Right) => false,
            _ => l >= r,
        };
        let (inset, width) = if use_left { (0., l) } else { (lane - r, r) };
        if a.square && width >= 64. {
            self.pen -= top;
            self.side = Some(Side {
                end: self.pen + total,
                inset,
                span: width,
            });
        } else {
            self.pen += depth + bottom;
        }
        Ok(())
    }
}

pub(crate) struct Typesetter {
    write: IDWriteFactory,
    font: IDWriteTextFormat,
    lines: Vec<DWRITE_LINE_METRICS>,
}

impl Typesetter {
    pub(crate) fn new() -> WinResult<Self> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let font = write.CreateTextFormat(
                w!("Yu Gothic UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.,
                w!("ja-JP"),
            )?;
            font.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK)?;
            Ok(Self {
                write,
                font,
                lines: Vec::new(),
            })
        }
    }
    pub(crate) fn measure(
        &self,
        kind: Kind,
        f: &Format,
        units: &[u16],
        base: u32,
        width: f64,
        vertical: bool,
    ) -> WinResult<(IDWriteTextLayout, f64, u32)> {
        let size = match kind {
            Kind::Heading(1) => 23.,
            Kind::Heading(2) => 20.,
            Kind::Heading(_) => 17.,
            Kind::Table => 14.,
            _ => 15.,
        };
        let (w, h) = if vertical { (1., width) } else { (width, 1.) };
        unsafe {
            let l = self
                .write
                .CreateTextLayout(units, &self.font, w as f32, h as f32)?;
            if vertical {
                l.SetReadingDirection(if f.cell_flow == CellFlow::UpThenRight {
                    DWRITE_READING_DIRECTION_BOTTOM_TO_TOP
                } else {
                    DWRITE_READING_DIRECTION_TOP_TO_BOTTOM
                })?;
                l.SetFlowDirection(match f.cell_flow {
                    CellFlow::UpThenRight | CellFlow::DownThenRight => {
                        DWRITE_FLOW_DIRECTION_LEFT_TO_RIGHT
                    }
                    _ => DWRITE_FLOW_DIRECTION_RIGHT_TO_LEFT,
                })?;
            }
            l.SetTextAlignment(match f.style.align.unwrap_or(Align::Left) {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                Align::Justify => DWRITE_TEXT_ALIGNMENT_JUSTIFIED,
            })?;
            let mut normal = f.style.font.clone();
            normal.size.get_or_insert(size);
            normal.bold.get_or_insert(matches!(kind, Kind::Heading(_)));
            normal.apply(&l, 0, units.len() as u32)?;
            for run in &f.runs {
                let start = run.start.max(base);
                let end = run.start + run.len;
                if end > start {
                    run.font.apply(&l, start - base, end - start)?
                }
            }
            let mut metrics = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut metrics)?;
            let depth = if vertical {
                metrics.width
            } else {
                metrics.height
            };
            Ok((l, depth as f64, metrics.lineCount))
        }
    }
    fn line_metrics(&mut self, layout: &IDWriteTextLayout, count: u32) -> WinResult<()> {
        self.lines.resize(count as usize, Default::default());
        let mut actual = 0;
        unsafe {
            layout.GetLineMetrics(Some(&mut self.lines), &mut actual)?;
        }
        self.lines.truncate(actual as usize);
        Ok(())
    }

    fn paragraph(&mut self, flow: &mut Flow, i: usize, row: &mut Row) -> WinResult<()> {
        let vertical = flow.page.vertical;
        let f = &mut row.formats[0];
        let units: Vec<_> = row.cells[0].encode_utf16().collect();
        let mut base = 0u32;
        row.width = flow.lane();
        let mut before = f.top();
        let after = f.style.after.unwrap_or(5.).min(360.);
        // Re-shape the remaining text only when a picture changes the line
        // width. Equal columns and page breaks share the original layout.
        loop {
            if flow.side.is_some_and(|s| flow.pen >= s.end) {
                flow.side = None;
            }
            if flow.pen >= flow.limit() {
                flow.advance(false)
            }
            if flow.side.is_some_and(|s| flow.pen + before >= s.end) {
                flow.side = None;
            }
            let (inset, span, limit) = flow.side.map_or((0., flow.lane(), flow.limit()), |s| {
                (s.inset, s.span, s.end.min(flow.limit()))
            });
            f.width = span;
            if units.is_empty() {
                let d = before + after + f.style.font.size.unwrap_or(15.) as f64;
                if flow.pen + d > limit && flow.side.is_some() {
                    flow.clear_side();
                    continue;
                }
                flow.room(d);
                let p = flow.place(i, inset, span, d);
                row.layouts.push(None);
                flow.push(p)?;
                row.height = d;
                flow.pen += d;
                return Ok(());
            }
            let width = (span - f.left() - 5. - f.style.right.unwrap_or(0.)).max(18.);
            let (layout, depth, count) =
                self.measure(row.kind, f, &units[base as usize..], base, width, vertical)?;
            let split = flow.pen + before + depth.ceil() > limit && count > 1;
            // Query before changing the bounds so DirectWrite can use the
            // line measurements it already computed for GetMetrics.
            if split {
                self.line_metrics(&layout, count)?
            }
            let full = depth.ceil().max(1.);
            unsafe {
                if vertical {
                    layout.SetMaxWidth(full as f32)?
                } else {
                    layout.SetMaxHeight((full + 1.) as f32)?
                }
            }
            let index = row.layouts.len();
            row.layouts.push(Some(layout));
            let mut skipped = 0.;
            let mut line = 0;
            let mut pos = base;
            loop {
                let available = flow.limit() - flow.pen - before;
                let beside = flow
                    .side
                    .map_or(f64::INFINITY, |s| s.end - flow.pen - before);
                let mut used = full - skipped;
                let mut next = units.len() as u32;
                if used > available.min(beside) {
                    if split {
                        used = 0.;
                        next = pos;
                        let first = line;
                        while let Some(m) = self.lines.get(line) {
                            let d = m.height as f64;
                            // A line intersecting the bottom edge of a picture
                            // still wraps beside it. The next line gets full width.
                            if used >= beside
                                || (used + d > available + 0.001
                                    && (line > first || flow.pen > 0. || flow.side.is_some()))
                            {
                                break;
                            }
                            used += d;
                            next += m.length;
                            line += 1;
                        }
                        if line == self.lines.len() {
                            next = units.len() as u32;
                        }
                    } else if used > available && (flow.pen > 0. || flow.side.is_some()) {
                        next = pos;
                    }
                }
                if next > pos {
                    let last = next as usize >= units.len();
                    let bottom = if last {
                        after.min((available - used).max(0.))
                    } else {
                        0.
                    };
                    let extent = before + used + bottom;
                    let mut piece = flow.place(i, inset, span, extent);
                    piece.base = base;
                    piece.start = pos;
                    piece.end = next;
                    piece.layout = index;
                    (piece.dx, piece.dy) = if vertical {
                        (used + bottom + skipped - full, f.left())
                    } else {
                        (f.left(), before - skipped)
                    };
                    flow.push(piece)?;
                    flow.pen += extent;
                    row.height += extent;
                    if last {
                        return Ok(());
                    }
                    skipped += used;
                    before = 0.;
                    pos = next;
                } else if flow.pen == 0. && flow.side.is_none() {
                    return Err(windows::Win32::Foundation::E_FAIL.into());
                }
                if flow.side.is_some() {
                    flow.clear_side();
                    base = pos;
                    if skipped == 0. {
                        row.layouts.pop();
                    }
                    break;
                }
                flow.advance(false);
            }
        }
    }

    // Balance the last page of a plain, equally spaced section. A column
    // break, table or floating image already determines its own geometry.
    fn balance(&mut self, flow: &mut Flow, rows: &[Row], start: usize) -> WinResult<()> {
        let cols = flow.page.columns;
        if cols == 1 {
            return Ok(());
        }
        let first = flow.pieces[start..]
            .iter()
            .rposition(|p| p.y < flow.page_y)
            .map_or(start, |i| start + i + 1);
        let tail = &flow.pieces[first..];
        if tail.is_empty()
            || tail.iter().any(|p| {
                let r = &rows[p.row];
                matches!(r.kind, Kind::Table | Kind::Image(_))
                    || r.formats[0].new_column
                    || r.layouts.len() > 1
            })
        {
            return Ok(());
        }
        let vertical = flow.page.vertical;
        let depth = |p: &Piece| if vertical { p.width } else { p.height };
        let mut ends = Vec::new();
        let mut total = 0.;
        for (j, p) in tail.iter().enumerate() {
            let row = &rows[p.row];
            if let Some(layout) = &row.layouts[p.layout] {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                unsafe {
                    layout.GetMetrics(&mut metrics)?;
                }
                if metrics.lineCount > 1 {
                    self.line_metrics(layout, metrics.lineCount)?;
                    let mut pos = p.base;
                    let mut d = if p.start == 0 {
                        row.formats[0].top()
                    } else {
                        0.
                    };
                    for line in &self.lines {
                        pos += line.length;
                        if pos <= p.start {
                            continue;
                        }
                        if pos >= p.end {
                            break;
                        }
                        d += line.height as f64;
                        ends.push((j, pos, total + d));
                    }
                }
            }
            total += depth(p);
            ends.push((j, p.end, total));
        }
        let lanes = cols.min(ends.len());
        let mut cuts = Vec::with_capacity(lanes);
        let mut previous = 0.;
        let mut next = 0;
        for remaining in (1..=lanes).rev() {
            let target = previous + (total - previous) / remaining as f64;
            let last = ends.len() - remaining;
            let mut index = next + ends[next..last].partition_point(|e| e.2 < target);
            if index > next && (target - ends[index - 1].2) < (ends[index].2 - target) {
                index -= 1;
            }
            if ends[index].2 - previous > flow.limit() {
                return Ok(());
            }
            cuts.push(ends[index]);
            previous = ends[index].2;
            next = index + 1;
        }
        let pieces = flow.pieces.split_off(first);
        flow.deepest = flow.start;
        let mut j = 0;
        let mut pos = pieces[0].start;
        let mut skipped = 0.;
        let mut total = 0.;
        for (col, (last, end, cut)) in cuts.into_iter().enumerate() {
            flow.column = col;
            flow.pen = 0.;
            while j <= last {
                let p = pieces[j];
                let d = if j == last {
                    cut - total
                } else {
                    depth(&p) - skipped
                };
                let rect = flow.place(p.row, 0., flow.lane(), d);
                let mut part = Piece {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    start: pos,
                    ..p
                };
                if vertical {
                    // Vertical lines start at the right edge of the shared
                    // layout. Move its right side into this narrower clip.
                    part.dx -= depth(&p) - skipped - d;
                } else {
                    part.dy -= skipped;
                }
                if j == last {
                    part.end = end
                }
                flow.push(part)?;
                total += d;
                flow.pen += d;
                if part.end != p.end {
                    skipped += d;
                    pos = end;
                    break;
                }
                j += 1;
                skipped = 0.;
                if j < pieces.len() {
                    pos = pieces[j].start;
                }
            }
        }
        Ok(())
    }

    fn table(
        &self,
        flow: &mut Flow,
        i: usize,
        row: &mut Row,
        attachments: &mut [Row],
        pictures: &Pictures,
    ) -> WinResult<()> {
        flow.clear_side();
        let vertical = flow.page.vertical;
        // Japanese text progresses to the left, but a table is one block
        // whose rows stack down the current column.
        let mut inset = 0.;
        let width = if !vertical {
            flow.lane()
        } else if let Some(t) = flow.table.take() {
            inset = t.used;
            t.width
        } else {
            if flow.pen > 0. && flow.limit() - flow.pen < 64. * row.cells.len() as f64 {
                flow.advance(false);
            }
            flow.limit() - flow.pen
        };
        row.columns(width);
        if row.width > width && (vertical || flow.page.columns > 1) {
            for f in &mut row.formats {
                f.x *= width / row.width;
                f.width *= width / row.width;
            }
            row.width = width;
        }
        for (cell, f) in row.cells.iter().zip(&row.formats) {
            let bottom = f.style.after.unwrap_or(5.).min(360.);
            if cell.is_empty() {
                row.layouts.push(None);
                row.height = row
                    .height
                    .max(f.top() + f.style.font.size.unwrap_or(14.) as f64 + bottom);
                continue;
            }
            let units: Vec<_> = cell.encode_utf16().collect();
            let width = (f.width - f.left() - 5. - f.style.right.unwrap_or(0.)).max(1.);
            let cell_vertical = f.cell_flow != CellFlow::Horizontal;
            let mut span = if cell_vertical {
                (units.len() as f64 * 16.).clamp(25., 600.)
            } else {
                width
            };
            let (layout, depth, _) =
                self.measure(Kind::Table, f, &units, 0, span, cell_vertical)?;
            unsafe {
                if cell_vertical {
                    if depth > width {
                        span = (span * depth / width).ceil().min(2000000.);
                        layout.SetMaxHeight(span as f32)?;
                    }
                    layout.SetMaxWidth(width as f32)?;
                } else {
                    span = depth.ceil();
                    layout.SetMaxHeight(span as f32 + 1.)?;
                }
            }
            row.height = row.height.max(f.top() + span + bottom);
            row.layouts.push(Some(layout));
        }
        if vertical {
            // Pictures are stored just before their text row. Fit them into
            // the same lane before deciding whether the whole row must move.
            let mut height = row.height;
            for a in attachments.iter_mut() {
                let f = &mut a.formats[0];
                if let Kind::Image(id) = a.kind {
                    let (w, h) = f.image.unwrap_or_else(|| pictures[id].size());
                    // If the text row alone fills a lane, keep the image
                    // legible and let the block extend the page.
                    let scale = 1f64.min(width / w).min(flow.lane() / h);
                    a.width = w * scale;
                    a.height = h * scale;
                    f.image = Some((a.width, a.height));
                } else {
                    let units: Vec<_> = a.cells[0].encode_utf16().collect();
                    let (layout, depth, _) = self.measure(a.kind, f, &units, 0, width, false)?;
                    a.width = width;
                    a.height = depth.ceil();
                    unsafe {
                        layout.SetMaxHeight(a.height as f32 + 1.)?;
                    }
                    a.layouts.push(Some(layout));
                }
                height += a.height;
            }
            if inset > 0. && inset + height > flow.lane() {
                flow.advance(false);
                inset = 0.;
            }
            let left = flow.limit() - width;
            for (j, a) in attachments.iter().enumerate() {
                flow.pen = left + (width - a.width) * 0.5;
                let p = flow.place(i - attachments.len() + j, inset, a.height, a.width);
                flow.push(p)?;
                inset += a.height;
            }
            flow.pen = left.max(0.);
            let piece = flow.place(i, inset, row.height, width);
            flow.push(piece)?;
            flow.table = Some(VerticalTable {
                width,
                used: inset + row.height,
            });
            flow.pen = flow.limit();
        } else {
            flow.room(row.height);
            let piece = flow.place(i, 0., row.width, row.height);
            flow.push(piece)?;
            flow.pen += row.height;
        }
        Ok(())
    }
}

fn arrange(doc: &mut Word) -> WinResult<()> {
    let mut typesetter = Typesetter::new()?;
    doc.page.normalize();
    let mut flow = Flow::new(doc.page);
    let mut sections = doc
        .sections
        .iter()
        .copied()
        .chain([(doc.rows.len(), doc.page)]);
    let mut end = 0;
    let mut section_start = 0;
    let mut i = 0;
    while i < doc.rows.len() {
        while i >= end {
            let Some((last, mut page)) = sections.next() else {
                break;
            };
            end = last;
            if end > i {
                page.normalize();
                flow.section(page);
                section_start = flow.pieces.len();
            }
        }
        let lead = &doc.rows[i].formats[0];
        // A row taller than its lane already covers the next column.
        let spilled = flow.table.as_ref().is_some_and(|t| t.used > flow.lane());
        if spilled
            || lead.new_page
                && i > 0
                && (flow.pen > 0.
                    || flow.side.is_some()
                    || flow.column > 0
                    || flow.start > flow.page_y + flow.page.top)
        {
            flow.advance(true)
        } else if lead.new_column && (i > 0 || flow.page.columns > 1) {
            flow.advance(false)
        }
        let mut count = 0;
        if flow.page.vertical && lead.table_attachment {
            count = doc.rows[i..end]
                .iter()
                .take_while(|r| r.formats[0].table_attachment)
                .count();
            if i + count >= end || doc.rows[i + count].kind != Kind::Table {
                // An incomplete table can leave a run of unattached images.
                // Lay them out normally without rescanning the run per image.
                for r in &mut doc.rows[i..i + count] {
                    r.formats[0].table_attachment = false;
                }
                count = 0;
            }
        }
        let (attachments, rest) = doc.rows[i..].split_at_mut(count);
        i += count;
        let row = &mut rest[0];
        if row.kind != Kind::Table {
            flow.table = None;
        }
        match row.kind {
            Kind::Image(id) => flow.picture(i, row, &doc.pictures[id])?,
            Kind::Table => typesetter.table(&mut flow, i, row, attachments, &doc.pictures)?,
            _ => typesetter.paragraph(&mut flow, i, row)?,
        }
        if i + 1 == end {
            typesetter.balance(&mut flow, &doc.rows, section_start)?;
        }
        i += 1;
    }
    for p in flow.pieces.iter().rev() {
        doc.rows[p.row].top = p.y;
    }
    doc.height = flow.bottom();
    doc.width = flow.width;
    doc.breaks = flow.breaks;
    doc.pieces = flow.pieces;
    doc.order = (0..doc.pieces.len()).map(|i| (i, 0.)).collect();
    doc.order.sort_unstable_by(|a, b| {
        doc.pieces[a.0]
            .y
            .total_cmp(&doc.pieces[b.0].y)
            .then(a.0.cmp(&b.0))
    });
    let mut far = 0f64;
    for (index, bottom) in &mut doc.order {
        let p = &doc.pieces[*index];
        far = far.max(p.y + p.height);
        *bottom = far;
    }
    Ok(())
}
pub(super) fn layout(doc: &mut Word) -> Result<(), String> {
    arrange(doc).map_err(|e| {
        if e.code() == windows::Win32::Foundation::E_BOUNDS {
            LARGE.to_owned()
        } else {
            "Word の本文をレイアウトできませんでした".to_owned()
        }
    })
}
