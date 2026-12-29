use super::{Attr, emu};
use crate::slides::geometry::{
    Direction::*,
    End,
    Preset::{self, *},
    Transform,
};

pub(super) fn preset(name: &str) -> Option<Preset> {
    Some(match name {
        "line" | "lineInv" | "straightConnector1" => Connector(1, false),
        "bentConnector2" => Connector(2, false),
        "bentConnector3" => Connector(3, false),
        "bentConnector4" => Connector(4, false),
        "bentConnector5" => Connector(5, false),
        "curvedConnector2" => Connector(2, true),
        "curvedConnector3" => Connector(3, true),
        "curvedConnector4" => Connector(4, true),
        "curvedConnector5" => Connector(5, true),
        "roundRect" | "flowChartAlternateProcess" => Round,
        "ellipse" | "flowChartConnector" => Oval,
        "flowChartDecision" | "diamond" => Diamond,
        "flowChartTerminator" => Terminator,
        "flowChartDocument" => Document,
        "flowChartExtract" | "triangle" => Triangle,
        "rtTriangle" => RightTriangle,
        "flowChartInputOutput" => InputOutput,
        "parallelogram" => Parallel,
        "trapezoid" => Trapezoid,
        "flowChartPreparation" => Preparation,
        "hexagon" => Hexagon,
        "octagon" => Octagon,
        "pentagon" => Pentagon,
        "star5" => Star,
        "plus" => Plus,
        "chevron" => Chevron,
        "homePlate" => HomePlate,
        "rightArrow" => Arrow(Right, false),
        "leftArrow" => Arrow(Left, false),
        "upArrow" => Arrow(Up, false),
        "downArrow" => Arrow(Down, false),
        "leftRightArrow" => Arrow(Right, true),
        "upDownArrow" => Arrow(Down, true),
        _ => return None,
    })
}
pub(super) fn transform(a: &Attr) -> Transform {
    Transform {
        flip_x: a.yes("flipH"),
        flip_y: a.yes("flipV"),
        degrees: (a.get("rot").parse::<i32>().unwrap_or(0) % 21600000) as f64 / 60000.,
    }
}
pub(super) fn width(a: &Attr) -> f32 {
    let w = emu(a.get("w")) as f32;
    if w > 0. { w.clamp(0.25, 96.) } else { 0. }
}
pub(super) fn end(a: &Attr) -> End {
    let size = |s: &str| match s {
        "sm" => -1,
        "lg" => 1,
        _ => 0,
    };
    End {
        kind: match a.get("type") {
            "triangle" => 1,
            "stealth" => 2,
            "diamond" => 3,
            "oval" => 4,
            "arrow" => 5,
            _ => 0,
        },
        width: size(a.get("w")),
        length: size(a.get("len")),
    }
}
pub(super) fn dash(a: &Attr) -> u8 {
    match a.get("val") {
        "sysDash" => 1,
        "sysDot" => 2,
        "sysDashDot" => 3,
        "sysDashDotDot" => 4,
        "dot" => 5,
        "dash" => 6,
        "lgDash" => 7,
        "dashDot" => 8,
        "lgDashDot" => 9,
        "lgDashDotDot" => 10,
        _ => 0,
    }
}

// Some writers save only the connection sites. Resolve those after the slide
// has been read, without changing z-order or overriding an explicit route.
pub(super) struct Connection {
    pub index: usize,
    pub geometry: super::Geometry,
    pub sites: [(u32, u32); 2],
}
fn site(b: super::Bounds, oval: bool, index: u32) -> Option<(f64, f64, bool)> {
    let k = if oval { index } else { index.checked_mul(2)? };
    if k >= 8 {
        return None;
    }
    let (sin, cos) = (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
    Some((
        b.x + b.w * (1. - sin) * 0.5,
        b.y + b.h * (1. - cos) * 0.5,
        k % 4 == 0,
    ))
}
pub(super) fn connect(page: &mut super::Slide, pending: Vec<Connection>) -> super::Res<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let mut objects = super::HashMap::new();
    for item in &page.items {
        if !item.line && item.object != 0 {
            objects
                .entry(item.object)
                .or_insert((item.rect, item.ellipse, item.transform));
        }
    }
    for mut c in pending {
        let ends = c.sites.map(|(id, k)| {
            let &(r, oval, transform) = objects.get(&id)?;
            let (x, y, vertical) = site(r, oval, k)?;
            let (x, y) = transform.point(r, x, y);
            let turn = transform.degrees.rem_euclid(180.);
            Some((x, y, vertical ^ (45.0..135.).contains(&turn)))
        });
        let [Some((x, y, vertical)), Some((u, v, _))] = ends else {
            page.omitted = true;
            continue;
        };
        let item = &mut page.items[c.index];
        let (dx, dy) = (u - x, v - y);
        let (w, h) = (dx.abs(), dy.abs());
        let (w, h) = if vertical { (h, w) } else { (w, h) };
        item.rect = super::bounds((x + u - w) * 0.5, (y + v - h) * 0.5, w, h);
        c.geometry.transform = if vertical {
            Transform {
                degrees: 90.,
                flip_x: dy < 0.,
                flip_y: dx > 0.,
            }
        } else {
            Transform {
                degrees: 0.,
                flip_x: dx < 0.,
                flip_y: dy < 0.,
            }
        };
        c.geometry.place(item, &[])?;
    }
    Ok(())
}
