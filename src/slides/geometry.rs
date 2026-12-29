// Geometry shared by DrawingML and OfficeArt. Build paths once in slide
// coordinates so zooming and animation use the same endpoints as the text.
use super::{BAD, Bounds, Res, Shape};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use windows_numerics::Vector2;

#[derive(Default, Clone, Copy)]
pub(crate) struct Transform {
    pub flip_x: bool,
    pub flip_y: bool,
    pub degrees: f64,
}
impl Transform {
    pub fn point(self, b: Bounds, x: f64, y: f64) -> (f64, f64) {
        if self.degrees == 0. {
            let x = if self.flip_x { 2. * b.x + b.w - x } else { x };
            let y = if self.flip_y { 2. * b.y + b.h - y } else { y };
            return (x, y);
        }
        let (cx, cy) = (b.x + b.w * 0.5, b.y + b.h * 0.5);
        let (x, y) = (
            if self.flip_x { cx - x } else { x - cx },
            if self.flip_y { cy - y } else { y - cy },
        );
        let (sin, cos) = self.degrees.to_radians().sin_cos();
        (cx + x * cos - y * sin, cy + x * sin + y * cos)
    }
}

#[derive(Default)]
pub(crate) struct Group {
    pub inner: Bounds,
    pub fill: Option<u32>,
    pub fill_transparency: f32,
    pub outer: Bounds,
    pub transform: Transform,
}
impl Group {
    pub fn map(&self, b: Bounds) -> Bounds {
        let mut r = b.map(self.inner, self.outer);
        let (x, y) = self
            .transform
            .point(self.outer, r.x + r.w * 0.5, r.y + r.h * 0.5);
        r.x = x - r.w * 0.5;
        r.y = y - r.h * 0.5;
        r
    }
}

#[derive(Default, PartialEq, Clone, Copy)]
pub(crate) enum Preset {
    #[default]
    Rect,
    Round,
    Oval,
    Diamond,
    Triangle,
    RightTriangle,
    Parallel,
    InputOutput,
    Trapezoid,
    Hexagon,
    Preparation,
    Octagon,
    Plus,
    Star,
    Pentagon,
    Chevron,
    HomePlate,
    Terminator,
    Document,
    Arrow(Direction, bool),
    Connector(u8, bool),
}
#[derive(PartialEq, Clone, Copy)]
pub(crate) enum Direction {
    Right,
    Left,
    Up,
    Down,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct End {
    // MSOLINEEND: none, triangle, stealth, diamond, oval, open.
    pub kind: u8,
    pub width: i8,
    pub length: i8,
}
pub(crate) struct Marker {
    pub points: Box<[Vector2]>,
    pub open: bool,
}
#[derive(Default)]
pub(crate) struct Geometry {
    pub preset: Preset,
    pub transform: Transform,
    pub adjust: [Option<f64>; 3],
    pub office_art: bool,
    pub ends: [End; 2],
    pub hidden_line: bool,
}

fn midpoint(a: Vector2, b: Vector2) -> Vector2 {
    Vector2 {
        X: (a.X + b.X) * 0.5,
        Y: (a.Y + b.Y) * 0.5,
    }
}
fn curved(points: &[Vector2]) -> Vec<Vector2> {
    let mut result = vec![points[0]];
    let mut a = points[0];
    for i in 1..points.len() - 1 {
        let corner = points[i];
        let b = if i + 2 == points.len() {
            points[i + 1]
        } else {
            midpoint(corner, points[i + 1])
        };
        result.extend([midpoint(a, corner), midpoint(corner, b), b]);
        a = b;
    }
    result
}

impl End {
    fn marker(self, path: &mut [Vector2], last: bool, weight: f32) -> Option<Marker> {
        if !(1..=5).contains(&self.kind) {
            return None;
        }
        let index = if last { path.len() - 1 } else { 0 };
        let tip = path[index];
        let next = (1..path.len())
            .map(|i| path[index.abs_diff(i)])
            .find(|v| *v != tip)?;
        let (dx, dy) = (next.X - tip.X, next.Y - tip.Y);
        let distance = dx.hypot(dy);
        if distance < 0.001 {
            return None;
        }
        let (dx, dy) = (dx / distance, dy / distance);
        let size = |level| {
            weight.max(2.5)
                * match level {
                    -1 => 2.,
                    1 => 5.,
                    _ => 3.,
                }
        };
        let len = size(self.length).min(distance * 0.8);
        let half = size(self.width) * 0.5;
        let at = |u: f32, v: f32| Vector2 {
            X: tip.X + dx * u * len - dy * v * half,
            Y: tip.Y + dy * u * len + dx * v * half,
        };
        let left = at(1., 1.);
        let right = at(1., -1.);
        let points = match self.kind {
            1 => vec![tip, left, right],
            2 => vec![tip, left, at(0.68, 0.), right],
            3 => vec![tip, at(0.5, 1.), at(1., 0.), at(0.5, -1.)],
            4 => (0..24)
                .map(|i| {
                    let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
                    at((1. + c) * 0.5, s)
                })
                .collect(),
            _ => vec![left, tip, right],
        };
        // Keep the shaft from poking through the tip of a solid arrow.
        if self.kind != 5 {
            path[index] = at(0.5, 0.);
        }
        Some(Marker {
            points: points.into_boxed_slice(),
            open: self.kind == 5,
        })
    }
}

impl Geometry {
    pub fn place(&self, s: &mut Shape, groups: &[Group]) -> Res<()> {
        let b = s.rect;
        if !b.valid() {
            return Err(BAD.into());
        }
        let map = |r| groups.iter().rev().fold(r, |r, g| g.map(r));
        // Paths are transformed vertex by vertex below. Keep the same local
        // axes for the bitmap, text layout, selection and hit testing.
        let mut t = self.transform;
        for g in groups.iter().rev() {
            let r = s.rect;
            s.rect = g.map(r);
            if t.degrees.rem_euclid(180.) == 90. && g.inner.w > 0. && g.inner.h > 0. {
                let w = r.w * g.outer.h / g.inner.h;
                let h = r.h * g.outer.w / g.inner.w;
                s.rect.x += (s.rect.w - w) * 0.5;
                s.rect.y += (s.rect.h - h) * 0.5;
                s.rect.w = w;
                s.rect.h = h;
            }
            if g.transform.flip_x != g.transform.flip_y {
                t.degrees = -t.degrees;
            }
            t.degrees += g.transform.degrees;
            t.flip_x ^= g.transform.flip_x;
            t.flip_y ^= g.transform.flip_y;
        }
        s.transform = t;
        s.ellipse = self.preset == Preset::Oval;
        if !s.rect.valid() {
            return Err(BAD.into());
        }
        if self.hidden_line {
            s.stroke = None;
        } else if s.weight > 0. {
            s.stroke.get_or_insert(0x506278);
        }
        let connector = matches!(self.preset, Preset::Connector(..));
        s.line = connector && !self.hidden_line;
        if connector {
            s.fmt.fill = None;
            if self.hidden_line {
                return Ok(());
            }
            s.stroke.get_or_insert(0x506278);
            if s.weight == 0. {
                s.weight = 1.5;
            }
        }
        let rotated =
            self.transform.degrees != 0. || groups.iter().any(|g| g.transform.degrees != 0.);
        if !rotated && matches!(self.preset, Preset::Rect | Preset::Oval) {
            return Ok(());
        }
        if !connector && (s.fmt.fill.is_none() && s.stroke.is_none() || b.w == 0. || b.h == 0.) {
            return Ok(());
        }
        let mut points = Vec::new();
        for (u, v) in self.vertices(b) {
            let (x, y) = self.transform.point(b, b.x + u * b.w, b.y + v * b.h);
            let r = map(Bounds {
                x,
                y,
                ..Default::default()
            });
            if !r.valid() {
                return Err(BAD.into());
            }
            points.push(Vector2 {
                X: r.x as f32,
                Y: r.y as f32,
            });
        }
        if connector {
            points.dedup();
            if points.len() < 2 {
                s.line = false;
                s.stroke = None;
                return Ok(());
            }
            if matches!(self.preset, Preset::Connector(_, true)) && points.len() > 2 {
                points = curved(&points);
                s.cubic = true;
            }
            if self.ends.iter().any(|e| e.kind != 0) {
                s.markers = self
                    .ends
                    .iter()
                    .enumerate()
                    .filter_map(|(i, e)| e.marker(&mut points, i == 1, s.weight))
                    .collect();
            }
        } else {
            if self.preset == Preset::Diamond {
                s.inset = s.rect.w * 0.18;
            }
            if s.fmt.fill.is_none() {
                points.push(points[0]);
            }
        }
        s.path = points.into_boxed_slice();
        Ok(())
    }

    fn vertices(&self, b: Bounds) -> Vec<(f64, f64)> {
        use Preset::*;
        let [a, bend, c] = self.adjust;
        let ss = b.w.min(b.h);
        let (w, h) = (b.w, b.h);
        let regular = |n: usize, star: bool| {
            // Fit all five outer points to the box, including the two
            // lower points which lie above the bottom of the unit circle.
            let (sx, sy) = if n == 5 || star {
                (1. / (TAU / 5.).sin(), 2. / (1. + (PI / 5.).cos()))
            } else {
                (1., 1.)
            };
            let inner = a.unwrap_or(0.19098).clamp(0., 0.5);
            (0..n)
                .map(|i| {
                    let angle = i as f64 * TAU / n as f64 - FRAC_PI_2;
                    let r = if star && i % 2 == 1 { inner } else { 0.5 };
                    (0.5 + sx * r * angle.cos(), sy * (0.5 + r * angle.sin()))
                })
                .collect()
        };
        match self.preset {
            Connector(n, _) => {
                let adj = |v: Option<f64>| v.unwrap_or(0.5).clamp(-64., 64.);
                let (x, y, z) = (adj(a), adj(bend), adj(c));
                let mut v = vec![(0., 0.)];
                match n {
                    2 => v.push((1., 0.)),
                    3 => v.extend([(x, 0.), (x, 1.)]),
                    4 => v.extend([(x, 0.), (x, y), (1., y)]),
                    5 => v.extend([(x, 0.), (x, y), (z, y), (z, 1.)]),
                    _ => {}
                }
                v.push((1., 1.));
                v
            }
            Rect => vec![(0., 0.), (1., 0.), (1., 1.), (0., 1.)],
            Round | Terminator => {
                let (rx, ry) = if self.preset == Terminator {
                    // The flow-chart symbol has elliptical ends on a fixed grid.
                    let radius = if self.office_art { 3470. } else { 3475. };
                    (radius / 21600., 0.5)
                } else {
                    let r = a.unwrap_or(1. / 6.).clamp(0., 0.5) * ss;
                    (r / w, r / h)
                };
                let mut v = Vec::new();
                for (i, (x, y)) in [(1. - rx, ry), (1. - rx, 1. - ry), (rx, 1. - ry), (rx, ry)]
                    .into_iter()
                    .enumerate()
                {
                    for j in 0..=8 {
                        let (s, c) = ((i as f64 - 1. + j as f64 / 8.) * FRAC_PI_2).sin_cos();
                        v.push((x + rx * c, y + ry * s));
                    }
                }
                v
            }
            Oval => regular(64, false),
            Diamond => vec![(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)],
            Triangle => vec![(a.unwrap_or(0.5).clamp(0., 1.), 0.), (1., 1.), (0., 1.)],
            RightTriangle => vec![(0., 0.), (1., 1.), (0., 1.)],
            Parallel | InputOutput | Trapezoid | Hexagon | Preparation | Chevron | HomePlate => {
                // Fixed flow-chart symbols use a fraction of the width. Adjustable
                // shapes use the 21600 grid in OfficeArt and the short side in DrawingML.
                let x = match self.preset {
                    InputOutput if self.office_art => 4230. / 21600.,
                    Preparation if self.office_art => 4350. / 21600.,
                    InputOutput | Preparation => 0.2,
                    Chevron | HomePlate if self.office_art => 1. - a.unwrap_or(0.75).clamp(0., 1.),
                    _ => {
                        let tip = matches!(self.preset, Chevron | HomePlate);
                        let t = a.unwrap_or(if tip { 0.5 } else { 0.25 });
                        let width = if self.office_art { t } else { ss * t / w };
                        let max = if tip || self.preset == Parallel {
                            1.
                        } else {
                            0.5
                        };
                        width.clamp(0., max)
                    }
                };
                match self.preset {
                    Parallel | InputOutput => vec![(x, 0.), (1., 0.), (1. - x, 1.), (0., 1.)],
                    Trapezoid if self.office_art => vec![(0., 0.), (1., 0.), (1. - x, 1.), (x, 1.)],
                    Trapezoid => vec![(x, 0.), (1. - x, 0.), (1., 1.), (0., 1.)],
                    Hexagon | Preparation => vec![
                        (0., 0.5),
                        (x, 0.),
                        (1. - x, 0.),
                        (1., 0.5),
                        (1. - x, 1.),
                        (x, 1.),
                    ],
                    _ => {
                        let mut v = vec![(0., 0.), (1. - x, 0.), (1., 0.5), (1. - x, 1.), (0., 1.)];
                        if self.preset == Chevron {
                            v.push((x, 0.5));
                        }
                        v
                    }
                }
            }
            Plus | Octagon => {
                let t = a
                    .unwrap_or(if self.preset == Plus { 0.25 } else { 0.29289 })
                    .clamp(0., 0.5);
                let (x, y) = if self.office_art {
                    (t, t)
                } else {
                    (ss * t / w, ss * t / h)
                };
                if self.preset == Octagon {
                    vec![
                        (0., y),
                        (x, 0.),
                        (1. - x, 0.),
                        (1., y),
                        (1., 1. - y),
                        (1. - x, 1.),
                        (x, 1.),
                        (0., 1. - y),
                    ]
                } else {
                    vec![
                        (x, 0.),
                        (1. - x, 0.),
                        (1. - x, y),
                        (1., y),
                        (1., 1. - y),
                        (1. - x, 1. - y),
                        (1. - x, 1.),
                        (x, 1.),
                        (x, 1. - y),
                        (0., 1. - y),
                        (0., y),
                        (x, y),
                    ]
                }
            }
            Star => regular(10, true),
            Pentagon => regular(5, false),
            Document => {
                let mut v = vec![(0., 0.), (1., 0.)];
                for i in 0..=32 {
                    let x = 1. - i as f64 / 32.;
                    v.push((x, 0.88 + 0.1 * (x * 2. * PI).sin()));
                }
                v
            }
            Arrow(direction, double) => {
                use Direction::*;
                let length = if matches!(direction, Right | Left) {
                    w
                } else {
                    h
                };
                // OfficeArt stores the shoulder position and shaft inset,
                // with the two axes exchanged for a vertical double arrow.
                let (head, inset) = if self.office_art {
                    let double_head = 4300. / 21600.;
                    match (direction, double) {
                        (Down | Up, true) => (bend.unwrap_or(double_head), a.unwrap_or(0.25)),
                        (_, true) => (a.unwrap_or(double_head), bend.unwrap_or(0.25)),
                        (Right | Down, false) => (1. - a.unwrap_or(0.75), bend.unwrap_or(0.25)),
                        (Left | Up, false) => (a.unwrap_or(0.25), bend.unwrap_or(0.25)),
                    }
                } else {
                    (
                        ss * bend.unwrap_or(0.5) / length,
                        (1. - a.unwrap_or(0.5)) * 0.5,
                    )
                };
                let x = head.clamp(0., if double { 0.5 } else { 1. });
                let y = inset.clamp(0., 0.5);
                let base = if double { x } else { 0. };
                let mut v = vec![
                    (base, y),
                    (1. - x, y),
                    (1. - x, 0.),
                    (1., 0.5),
                    (1. - x, 1.),
                    (1. - x, 1. - y),
                    (base, 1. - y),
                ];
                if double {
                    v.extend([(x, 1.), (0., 0.5), (x, 0.)]);
                }
                v.into_iter()
                    .map(|(x, y)| match direction {
                        Right => (x, y),
                        Left => (1. - x, y),
                        Up => (y, 1. - x),
                        Down => (y, x),
                    })
                    .collect()
            }
        }
    }
}
