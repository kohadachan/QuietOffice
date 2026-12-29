use super::{COLS, INVALID, Pos, ROWS, Res, Sheet, rgb};
use crate::{
    View,
    package::{Node::*, Package, walk},
    pptx::shapes,
    slides::{Bounds, geometry::Geometry},
    word::Pictures,
};
use std::{
    collections::HashMap,
    io::{Read, Seek},
};

#[derive(Default)]
pub(super) struct Media {
    pub pictures: Pictures,
    images: HashMap<String, Option<usize>>,
    count: usize,
}

#[derive(Default)]
struct Marker {
    row: Option<usize>,
    col: Option<usize>,
    dx: f64,
    dy: f64,
}
impl Marker {
    fn cell(&self) -> Option<Pos> {
        Some((
            self.row.filter(|&r| r < ROWS)?,
            self.col.filter(|&c| c < COLS)?,
        ))
    }
    fn point(&self, v: &View) -> (f64, f64) {
        let (r, c) = self.cell().unwrap();
        (
            v.x.edges[c] + self.dx * v.zoom,
            v.y.edges[r] + self.dy * v.zoom,
        )
    }
}

#[derive(Default)]
pub(crate) struct Object {
    from: Marker,
    to: Option<Marker>,
    size: (f64, f64),
    pub image: Option<usize>,
    pub crop: [f32; 4],
    pub transparency: f32,
    pub geometry: Geometry,
    pub fill: Option<u32>,
    pub stroke: Option<u32>,
    pub weight: f32,
}
impl Object {
    pub fn last_cell(&self) -> Pos {
        let (r, c) = self.from.cell().unwrap();
        let (u, d) = self.to.as_ref().and_then(Marker::cell).unwrap_or((r, c));
        (r.max(u), c.max(d))
    }
    pub fn bounds(&self, v: &View) -> Bounds {
        let (x, y) = self.from.point(v);
        let (w, h) = if let Some(end) = &self.to {
            let (right, bottom) = end.point(v);
            (right - x, bottom - y)
        } else {
            (self.size.0 * v.zoom, self.size.1 * v.zoom)
        };
        Bounds { x, y, w, h }
    }
}

fn pixels(s: &str) -> Option<f64> {
    let value = s.trim().parse::<i64>().ok()? as f64 / 9525.;
    (value.abs() <= 1_000_000.).then_some(value)
}

impl Media {
    pub(super) fn load<R: Read + Seek>(
        &mut self,
        pkg: &mut Package<R>,
        sheet: &str,
        id: &str,
        s: &mut Sheet,
    ) -> Res<()> {
        let links = pkg.links(sheet)?;
        let (kind, part) = links.get(id).ok_or(INVALID)?;
        if kind != "drawing" {
            return Err(INVALID.into());
        }
        let links = pkg.links(part)?;
        let mut obj = Object::default();
        let mut hidden = false;
        let mut unsupported = false;
        let mut picture = false;
        walk(&pkg.part(part)?, "wsDr", |n, path, event| {
            if path.len() == 1 && matches!(event, Open(_)) {
                if self.count >= 25_000 {
                    return Err(crate::LARGE.into());
                }
                self.count += 1;
                obj = Object::default();
                hidden = false;
                picture = false;
                unsupported = !matches!(n, "twoCellAnchor" | "oneCellAnchor");
                if n == "twoCellAnchor" {
                    obj.to = Some(Marker::default())
                }
                return Ok(());
            }
            if path.len() < 2 {
                return Ok(());
            }
            if path.len() == 2 && matches!(event, Close) {
                if hidden {
                    return Ok(());
                }
                if unsupported
                    || obj.from.cell().is_none()
                    || obj
                        .to
                        .as_ref()
                        .map_or(obj.size.0 <= 0. || obj.size.1 <= 0., |m| m.cell().is_none())
                    || (picture && obj.image.is_none())
                    || (obj.image.is_none() && obj.fill.is_none() && obj.stroke.is_none())
                {
                    s.drawings = true;
                } else {
                    s.objects.push(std::mem::take(&mut obj));
                }
                return Ok(());
            }
            if unsupported || hidden {
                return Ok(());
            }
            let parent = path.last().unwrap().as_str();
            match (n, event) {
                (_, Text(text)) if path.len() == 4 && matches!(path[2].as_str(), "from" | "to") => {
                    let m = if path[2] == "from" {
                        &mut obj.from
                    } else if let Some(m) = &mut obj.to {
                        m
                    } else {
                        return Ok(());
                    };
                    match n {
                        "row" => m.row = text.trim().parse().ok(),
                        "col" => m.col = text.trim().parse().ok(),
                        "colOff" => m.dx = pixels(text).ok_or(INVALID)?,
                        "rowOff" => m.dy = pixels(text).ok_or(INVALID)?,
                        _ => {}
                    }
                }
                ("ext", Open(a)) if path.len() == 2 => {
                    obj.size = (
                        pixels(a.get("cx")).unwrap_or_default(),
                        pixels(a.get("cy")).unwrap_or_default(),
                    );
                }
                ("pic", Open(_)) if path.len() == 2 => picture = true,
                ("graphicFrame" | "grpSp" | "cxnSp" | "contentPart", Open(_))
                    if path.len() == 2 =>
                {
                    unsupported = true
                }
                ("cNvPr", Open(a)) => hidden = a.yes("hidden"),
                ("blip", Open(a)) if picture && parent == "blipFill" => {
                    obj.image = pkg.embedded_image(&links, a, &mut self.images, &mut self.pictures);
                }
                ("srcRect", Open(a)) if parent == "blipFill" => obj.crop = a.crop(),
                ("alphaModFix", Open(a)) if parent == "blip" => {
                    a.image_alpha(&mut obj.transparency)
                }
                ("xfrm", Open(a)) if parent == "spPr" => {
                    obj.geometry.transform = shapes::transform(a)
                }
                ("prstGeom", Open(a)) if parent == "spPr" && !picture => {
                    if let Some(preset) = shapes::preset(a.get("prst")) {
                        obj.geometry.preset = preset
                    } else {
                        unsupported = true
                    }
                }
                ("ln", Open(a)) if parent == "spPr" => obj.weight = shapes::width(a),
                ("noFill", Open(_)) if parent == "ln" => obj.geometry.hidden_line = true,
                ("srgbClr", Open(a)) if parent == "solidFill" && !picture => {
                    match path[path.len() - 2].as_str() {
                        "ln" => obj.stroke = rgb(a.get("val")),
                        "spPr" => obj.fill = rgb(a.get("val")),
                        _ => {}
                    }
                }
                ("t", Text(t)) if !t.trim().is_empty() => s.drawings = true,
                _ => {}
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn book(extra: &str) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        let mut put = |name: &str, data: &[u8]| {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        };
        put("xl/workbook.xml",br#"<workbook xmlns:r="r"><sheets><sheet name="Pictures" r:id="s"/></sheets></workbook>"#);
        put("xl/_rels/workbook.xml.rels",br#"<Relationships><Relationship Id="s" Type="x/worksheet" Target="sheet.xml"/></Relationships>"#);
        put("xl/sheet.xml",br#"<worksheet xmlns:r="r"><sheetData><row><c><v>42</v></c></row></sheetData><drawing r:id="d"/></worksheet>"#);
        put("xl/_rels/sheet.xml.rels",br#"<Relationships><Relationship Id="d" Type="x/drawing" Target="drawings/a.xml"/></Relationships>"#);
        put(
            "xl/drawings/_rels/a.xml.rels",
            br#"<Relationships>
        <Relationship Id="p" Type="x/image" Target="../media/red.png"/>
        <Relationship Id="e" Type="x/image" TargetMode="External" Target="../media/red.png"/>
        </Relationships>"#,
        );
        put("xl/media/red.png", crate::word_tests::PNG);
        put("xl/drawings/a.xml",format!(r#"<wsDr xmlns:r="r">
        <twoCellAnchor><from><col>1</col><row>1</row></from><to><col>3</col><row>4</row></to>
        <pic><blipFill><blip r:embed="p"/><srcRect l="10000"/></blipFill></pic></twoCellAnchor>
        <oneCellAnchor><from><col>4</col><colOff>95250</colOff><row>1</row></from><ext cx="762000" cy="571500"/>
        <pic><blipFill><blip r:embed="p"/></blipFill></pic></oneCellAnchor>
        <oneCellAnchor><from><col>1</col><row>1</row></from><ext cx="381000" cy="381000"/>
        <sp><spPr><prstGeom prst="ellipse"/><ln w="38100"><solidFill><srgbClr val="0000FF"/></solidFill></ln></spPr></sp></oneCellAnchor>
        {extra}</wsDr>"#).as_bytes());
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn worksheet_pictures_share_pixels_and_follow_zoom() {
        let bytes = crate::tests::fixture("pictures.xlsx", book(""));
        let crate::Document::Excel(mut grid) = crate::package::parse(Cursor::new(bytes)).unwrap()
        else {
            panic!()
        };
        let mut v = View {
            zoom: 1.,
            ..Default::default()
        };
        grid.start(&mut v);
        assert_eq!(grid.pictures.len(), 1);
        let sheet = &grid.sheets[0];
        assert_eq!(sheet.size, (1, 1));
        assert!(!sheet.drawings);
        assert_eq!(sheet.objects.len(), 3);
        assert_eq!(sheet.objects[0].crop[0], 0.1);
        assert_eq!(sheet.objects[2].stroke, Some(0x0000ff));
        let b = sheet.objects[0].bounds(&v);
        assert_eq!((b.x, b.y, b.w, b.h), (64., 20., 128., 60.));
        v.zoom = 2.;
        grid.rescale(&mut v);
        let b = grid.sheets[0].objects[1].bounds(&v);
        assert_eq!((b.x, b.y, b.w, b.h), (532., 40., 160., 120.));
    }

    #[test]
    fn unsupported_anchors_and_external_images_leave_cells_readable() {
        let data = book(
            r#"<oneCellAnchor><from><col>1</col><row>2</row></from><ext cx="100000" cy="200000"/>
        <pic><blipFill><blip r:embed="e"/></blipFill></pic></oneCellAnchor>
        <twoCellAnchor><from><col>0</col><row>0</row></from><to><col>16384</col><row>1048576</row></to>
        <pic><blipFill><blip r:embed="p"/></blipFill></pic></twoCellAnchor>"#,
        );
        let sheets = crate::xlsx::parse(Cursor::new(data)).unwrap();
        assert!(sheets[0].drawings);
        assert_eq!(sheets[0].objects.len(), 3);
        assert_eq!(sheets[0].text((0, 0)), "42");
    }
}
