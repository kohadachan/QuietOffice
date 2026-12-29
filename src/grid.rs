use crate::{
    View,
    xlsx::{self, Area, Pos, Sheet},
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub(crate) const LEFT: f64 = 48.;
pub(crate) const NAME: f64 = 84.;
pub(crate) const TOP: f64 = 24.;
pub(crate) const GRID: f64 = 44.;
pub(crate) const FOOT: f64 = 24.;
pub(crate) const TAB: f64 = 112.;
pub(crate) const NOTICE: f64 = 170.;

#[derive(Default)]
pub(crate) struct Grid {
    pub(crate) pictures: crate::word::Pictures,
    pub(crate) shape_heights: Vec<f64>,
    pub(crate) found_shape: usize,
    pub(crate) sheets: Vec<Sheet>,
    pub(crate) active: usize,
    pub(crate) first: usize,
    pub(crate) anchor: Pos,
    pub(crate) end: Pos,
    pub(crate) pan: f64,
}
impl From<Vec<Sheet>> for Grid {
    fn from(sheets: Vec<Sheet>) -> Self {
        Self {
            sheets,
            ..Default::default()
        }
    }
}
impl Grid {
    pub(crate) fn sheet(&self) -> Option<&Sheet> {
        self.sheets.get(self.active)
    }
    pub(crate) fn tabs(&self, v: &View) -> usize {
        ((v.width
            - LEFT
            - if self.sheet().is_some_and(|s| s.drawings) && v.width >= LEFT + TAB + NOTICE {
                NOTICE
            } else {
                0.
            })
            / TAB)
            .floor()
            .max(1.) as usize
    }
    pub(crate) fn start(&mut self, v: &mut View) {
        let active = self.sheets.iter().position(|s| !s.hidden).unwrap_or(0);
        self.select(v, active)
    }
    fn select(&mut self, v: &mut View, i: usize) {
        if i >= self.sheets.len() {
            return;
        }
        self.active = i;
        self.found_shape = 0;
        self.pan = 0.;
        v.drag = false;
        v.message.clear();
        v.x.offset = 0.;
        v.y.offset = 0.;
        self.rescale(v);
        self.anchor = (v.y.hit(0.).unwrap_or(0), v.x.hit(0.).unwrap_or(0));
        self.end = self.anchor;
        self.first = self.first.min(i).max((i + 1).saturating_sub(self.tabs(v)));
    }
    pub(crate) fn rescale(&mut self, v: &mut View) {
        let Some(s) = self.sheets.get(self.active) else {
            return;
        };
        self.shape_heights = vec![0.; s.shapes.len()];
        let z = v.zoom;
        // Match Excel at 100%: 7 px per character unit and 96 px per 72 pt.
        let mut size = (s.size.0.max(100), s.size.1.max(26));
        for object in &s.objects {
            let (row, col) = object.last_cell();
            size = (size.0.max(row + 1), size.1.max(col + 1));
        }
        v.x.init(size.1, |c| s.widths.get(&c).unwrap_or(&s.width) * 7. * z);
        v.y.init(size.0, |r| {
            s.heights.get(&r).unwrap_or(&s.height) * 4. / 3. * z
        });
        for object in &s.objects {
            let b = object.bounds(v);
            v.x.extent = v.x.extent.max(b.x + b.w);
            v.y.extent = v.y.extent.max(b.y + b.h);
        }
    }
    pub(crate) fn area(&self) -> Area {
        let ((r, c), (u, v)) = (self.anchor, self.end);
        let mut area = ((r.min(u), c.min(v)), (r.max(u), c.max(v)));
        let Some(sheet) = self.sheet() else {
            return area;
        };
        // Expanding one edge can bring another merge into the selection.
        // Always start from the two pointer cells so dragging back can shrink it.
        loop {
            let before = area;
            for &((t, l), (b, k)) in &sheet.merges {
                let ((top, left), (bottom, right)) = area;
                if t > bottom {
                    break;
                }
                if b >= top && l <= right && k >= left {
                    area = ((top.min(t), left.min(l)), (bottom.max(b), right.max(k)));
                }
            }
            if area == before {
                return area;
            }
        }
    }
    pub(crate) fn mouse(&mut self, v: &mut View, x: f64, y: f64, down: bool) {
        if self.sheet().is_none() {
            return;
        }
        if down && y >= v.height - FOOT {
            if x < LEFT / 2. {
                self.first = self.first.saturating_sub(1)
            } else if x < LEFT {
                self.first = (self.first + 1).min(self.sheets.len().saturating_sub(self.tabs(v)))
            } else if x < LEFT + TAB * self.tabs(v) as f64 {
                self.select(v, self.first + ((x - LEFT) / TAB) as usize)
            }
            return;
        }
        if down && (x < LEFT || y < GRID) {
            return;
        }
        if let (Some(r), Some(c)) = (v.y.hit(y - GRID), v.x.hit(x - LEFT)) {
            let mut p = (r, c);
            if let Some(&(a, _)) = self.sheets[self.active]
                .merges
                .iter()
                .find(|&&((t, l), (b, h))| r >= t && r <= b && c >= l && c <= h)
            {
                p = a
            }
            if down {
                self.found_shape = 0;
                self.pan = 0.;
                self.anchor = p;
                v.drag = true;
                v.message.clear()
            }
            self.end = p;
            if !down {
                v.x.reveal(c);
                v.y.reveal(r)
            }
        }
    }
    pub(crate) fn selected_shape_text(&self) -> Option<&str> {
        self.sheet()?
            .shapes
            .get(self.found_shape.checked_sub(1)?)
            .map(|s| s.text.as_str())
    }
    pub(crate) fn tsv(&self) -> Result<Vec<u16>, String> {
        if let Some(text) = self.selected_shape_text() {
            return Ok(text.encode_utf16().collect());
        }
        let s = self.sheet().ok_or("シートがありません")?;
        // A single merged cell copies just its value, without empty TSV fields.
        let ((r, c), (u, v)) = if self.anchor == self.end {
            (self.anchor, self.end)
        } else {
            self.area()
        };
        if (u - r + 1) * (v - c + 1) > 2_000_000 {
            return Err("コピー範囲が大きすぎます".into());
        }
        let mut text = String::new();
        for row in r..=u {
            if row > r {
                text.push_str("\r\n")
            }
            for col in c..=v {
                if col > c {
                    text.push('\t')
                }
                let value = s.plain((row, col));
                if value.contains(['\t', '\n', '\r', '"']) {
                    text.push('"');
                    text += &value.replace('"', "\"\"");
                    text.push('"')
                } else {
                    text += &value
                }
                if text.len() > 32 * 1024 * 1024 {
                    return Err("コピーする文字数が多すぎます".into());
                }
            }
        }
        Ok(text.encode_utf16().collect())
    }
    pub(crate) fn find(&mut self, v: &mut View, query: &str, back: bool) {
        let Some(s) = self.sheet() else { return };
        if query.is_empty() {
            return;
        }
        use std::ops::Bound::{Excluded, Unbounded};
        let q = query.to_lowercase();
        let matches = |(_, cell): &(&Pos, &xlsx::Cell)| cell.plain().to_lowercase().contains(&q);
        let cell = if back {
            let upper = if self.found_shape == 0 {
                Excluded(self.anchor)
            } else {
                std::ops::Bound::Included(self.anchor)
            };
            s.cells
                .range((Unbounded, upper))
                .rev()
                .chain(s.cells.range(self.anchor..).rev())
                .find(matches)
        } else {
            s.cells
                .range((Excluded(self.anchor), Unbounded))
                .chain(s.cells.range(..=self.anchor))
                .find(matches)
        };
        let current = (self.anchor, self.found_shape);
        let hits = s
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, shape)| shape.text.to_lowercase().contains(&q))
            .map(|(i, shape)| ((shape.start.0 as usize, shape.start.1 as usize), i + 1))
            .chain(cell.map(|(&p, _)| (p, 0)));
        let hit = if back {
            hits.max_by_key(|&k| (k < current, k))
        } else {
            hits.min_by_key(|&k| (k <= current, k))
        };
        if let Some((p, index)) = hit {
            let start = index.checked_sub(1).map(|i| s.shapes[i].start);
            self.found_shape = index;
            self.pan = 0.;
            self.anchor = p;
            self.end = p;
            v.x.reveal(p.1);
            v.y.reveal(p.0);
            if let Some((row, col)) = start {
                v.x.offset = v.x.coordinate(col);
                v.y.offset = v.y.coordinate(row);
            }
            v.message.clear();
        } else {
            v.message = "見つかりませんでした".into()
        }
    }
    pub(crate) fn resize(&self, v: &mut View) {
        v.x.page = (v.width - LEFT).max(1.);
        v.y.page = (v.height - GRID - FOOT).max(1.);
    }
    pub(crate) fn key(&mut self, v: &mut View, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        match k {
            VK_A if ctrl => {
                if let Some(s) = self.sheet() {
                    self.end = (s.size.0 - 1, s.size.1 - 1);
                    self.found_shape = 0;
                    self.anchor = (0, 0);
                    self.pan = 0.;
                    v.message.clear()
                }
            }
            VK_LEFT if shift => self.pan = (self.pan - v.width * 0.65).max(0.),
            VK_RIGHT if shift => self.pan += v.width * 0.65,
            VK_PRIOR if ctrl => self.select(v, self.active.saturating_sub(1)),
            VK_NEXT if ctrl => self.select(v, self.active + 1),
            VK_HOME if ctrl => {
                self.found_shape = 0;
                self.anchor = (0, 0);
                self.pan = 0.;
                self.end = self.anchor;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_includes_whole_merged_blocks_in_both_directions() {
        let mut sheet = Sheet {
            height: 15.,
            width: 10.,
            size: (11, 10),
            merges: vec![((4, 0), (10, 3)), ((4, 5), (10, 9))],
            ..Default::default()
        };
        for (col, text) in [(0, "Left"), (5, "Right")] {
            sheet.cells.insert(
                (4, col),
                xlsx::Cell {
                    text: text.into(),
                    numeric: false,
                    style: Default::default(),
                },
            );
        }
        let mut grid = Grid::from(vec![sheet]);
        let mut view = View {
            zoom: 1.,
            width: 900.,
            height: 500.,
            ..Default::default()
        };
        grid.start(&mut view);
        grid.resize(&mut view);
        let copy = |g: &Grid| String::from_utf16(&g.tsv().unwrap()).unwrap();
        for (from, to) in [(175., 595.), (595., 175.)] {
            grid.mouse(&mut view, LEFT + from, GRID + 190., true);
            grid.mouse(&mut view, LEFT + to, GRID + 110., false);
            assert_eq!(grid.area(), ((4, 0), (10, 9)));
            let text = copy(&grid);
            assert_eq!(text.lines().count(), 7);
            assert!(text.lines().all(|line| line.split('\t').count() == 10));
            assert!(text.starts_with("Left\t\t\t\t\tRight"));
            grid.mouse(&mut view, LEFT + from, GRID + 90., false);
            assert_eq!(copy(&grid), if from < to { "Left" } else { "Right" });
        }
    }

    #[test]
    fn selection_expands_through_intersecting_merges_only() {
        let mut grid = Grid::from(vec![Sheet {
            merges: vec![((0, 3), (1, 3)), ((1, 4), (4, 4)), ((2, 1), (2, 3))],
            ..Default::default()
        }]);
        grid.anchor = (1, 1);
        grid.end = (3, 2);
        assert_eq!(grid.area(), ((0, 1), (3, 3)));
    }

    #[test]
    fn zoom_preserves_selection_and_switching_sheets_resets_it() {
        let sheet = |hidden| Sheet {
            hidden,
            height: 15.,
            width: 10.,
            size: (1000, 40),
            ..Default::default()
        };
        let mut v = View {
            zoom: 1.,
            width: 300.,
            height: 320.,
            ..Default::default()
        };
        let mut grid = Grid::from(vec![sheet(true), sheet(false), sheet(false)]);
        grid.start(&mut v);
        grid.resize(&mut v);
        assert_eq!(grid.active, 1);
        assert_eq!((v.x.page, v.y.page), (252., 252.));
        grid.key(&mut v, VK_A, true, false);
        v.x.offset = 140.;
        v.y.offset = 600.;
        v.zoom(0.5);
        grid.rescale(&mut v);
        assert_eq!(grid.area(), ((0, 0), (999, 39)));
        assert_eq!((v.x.hit(0.), v.y.hit(0.)), (Some(2), Some(30)));
        grid.key(&mut v, VK_NEXT, true, false);
        assert_eq!((grid.active, grid.first), (2, 1));
        assert_eq!((v.x.offset, v.y.offset), (0., 0.));
        assert_eq!(grid.area(), ((0, 0), (0, 0)));
        assert_eq!((v.x.edges[1], v.y.edges[1]), (105., 30.));
        grid.key(&mut v, VK_PRIOR, true, false);
        assert_eq!(grid.active, 1);
    }

    #[test]
    fn search_includes_each_shape_at_the_same_cell() {
        let mut sheet = Sheet {
            height: 15.,
            width: 10.,
            size: (300, 40),
            ..Default::default()
        };
        for text in ["☑ abc", "ABC"] {
            sheet.shapes.push(xlsx::Shape {
                start: (200.5, 32.25),
                end: (202., 34.),
                text: text.into(),
                boxed: false,
            });
        }
        sheet.cells.insert(
            (200, 32),
            xlsx::Cell {
                text: "abc".into(),
                numeric: false,
                style: Default::default(),
            },
        );
        let mut v = View {
            zoom: 1.,
            ..Default::default()
        };
        let mut grid = Grid::from(vec![sheet]);
        grid.start(&mut v);
        v.height = 300.;
        let copy = |g: &Grid| String::from_utf16(&g.tsv().unwrap()).unwrap();
        grid.find(&mut v, "abc", false);
        assert_eq!((grid.anchor, grid.found_shape), ((200, 32), 0));
        assert_eq!(copy(&grid), "abc");
        grid.find(&mut v, "abc", false);
        assert_eq!(grid.found_shape, 1);
        assert_eq!(copy(&grid), "☑ abc");
        assert_eq!((v.x.offset, v.y.offset), (32.25 * 70., 200.5 * 20.));
        v.zoom(0.5);
        grid.rescale(&mut v);
        assert_eq!(v.y.coordinate(200.5), v.y.offset);
        grid.find(&mut v, "abc", false);
        assert_eq!(grid.found_shape, 2);
        assert_eq!(copy(&grid), "ABC");
        grid.find(&mut v, "abc", false);
        assert_eq!(grid.found_shape, 0);
        grid.find(&mut v, "abc", true);
        assert_eq!(grid.found_shape, 2);
        assert_eq!(copy(&grid), "ABC");
        grid.mouse(&mut v, LEFT + 1., GRID + 1., true);
        assert_eq!(grid.found_shape, 0);
        assert_eq!(copy(&grid), "abc");
    }
    #[test]
    fn selection_copy_search_and_tabs() {
        let mut sheet = Sheet {
            height: 15.,
            width: 10.,
            size: (1000, 3),
            ..Default::default()
        };
        for (p, t) in [
            ((0, 0), "Alpha"),
            ((0, 2), "行\n末"),
            ((1, 1), "10%"),
            ((999, 1), "ALPHA"),
        ] {
            sheet.cells.insert(
                p,
                xlsx::Cell {
                    text: t.into(),
                    numeric: false,
                    style: Default::default(),
                },
            );
        }
        let mut v = View {
            zoom: 1.,
            width: 300.,
            height: 320.,
            ..Default::default()
        };
        let mut grid = Grid::from(vec![sheet, Sheet::default(), Sheet::default()]);
        grid.start(&mut v);
        v.y.page = 200.;
        v.x.page = 300.;
        grid.mouse(&mut v, LEFT + 185., GRID + 25., true);
        grid.mouse(&mut v, LEFT + 1., GRID + 1., false);
        assert_eq!(
            String::from_utf16(&grid.tsv().unwrap()).unwrap(),
            "Alpha\t\t\"行\n末\"\r\n\t10%\t"
        );
        grid.find(&mut v, "alpha", false);
        assert_eq!(grid.anchor, (999, 1));
        assert!(v.y.offset > 0.);
        grid.find(&mut v, "alpha", false);
        assert_eq!(grid.anchor, (0, 0));
        grid.find(&mut v, "alpha", true);
        assert_eq!(grid.anchor, (999, 1));
        grid.find(&mut v, "%", true);
        assert_eq!(grid.anchor, (1, 1));
        grid.select(&mut v, 2);
        assert_eq!((grid.active, grid.first), (2, 1));
    }
}
