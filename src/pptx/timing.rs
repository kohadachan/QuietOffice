use super::*;
use crate::{
    package::Node,
    slides::animation::{Action, Effect, MAX_EFFECTS},
};

#[derive(Default)]
pub(super) struct Timing {
    current: Option<Pending>,
}
struct Pending {
    depth: usize,
    target: u32,
    action: Option<Action>,
    out: bool,
    with_previous: bool,
    duration: u32,
    delay: u32,
    preset: bool,
    emphasis: bool,
    paragraph: bool,
}

fn motion(raw: &str) -> Option<Action> {
    // Only a single straight segment, expressed relative to the slide.
    let mut words = raw.split_ascii_whitespace();
    let coord = |s: &str| s.parse::<f32>().ok().filter(|n| n.abs() <= 8.);
    if words.next()? != "M" {
        return None;
    }
    let (x, y) = (coord(words.next()?)?, coord(words.next()?)?);
    if words.next()? != "L" {
        return None;
    }
    let (dx, dy) = (coord(words.next()?)? - x, coord(words.next()?)? - y);
    if !matches!(words.next(), None | Some("E")) {
        return None;
    }
    Some(Action::Move(dx, dy))
}
impl Timing {
    pub fn read(&mut self, page: &mut Slide, n: &str, p: &[String], e: Node) {
        if page.effects.len() >= MAX_EFFECTS {
            if n == "spTgt" {
                page.omitted = true;
            }
            return;
        }
        if matches!(e, Close) && self.current.as_ref().is_some_and(|c| p.len() == c.depth) {
            if let Some(c) = self.current.take()
                && let Some(action) = c.action
            {
                // Text is displayed as one layout. A paragraph build must
                // not make already visible lines disappear and re-enter.
                if c.paragraph
                    && !matches!(action, Action::Move(..))
                    && page
                        .effects
                        .iter()
                        .rev()
                        .find(|fx| fx.target == c.target && !matches!(fx.action, Action::Move(..)))
                        .is_some_and(|fx| fx.out == c.out)
                {
                    return;
                }
                page.schedule(
                    Effect {
                        target: c.target,
                        action,
                        out: c.out,
                        start: c.delay,
                        duration: c.duration,
                    },
                    c.with_previous,
                );
            } else {
                page.omitted = true;
            }
            return;
        }
        let Open(a) = e else {
            return;
        };
        if self.current.is_none() {
            let class = a.get("presetClass");
            let preset = n == "cTn" && matches!(class, "entr" | "exit" | "emph" | "path");
            if !preset && !matches!(n, "animEffect" | "animMotion" | "set") {
                return;
            }
            let action = match (class, a.get("presetID")) {
                ("entr" | "exit", "1") => Some(Action::Appear),
                ("entr" | "exit", "10") => Some(Action::Fade),
                ("entr" | "exit", "2") => Some(match a.get("presetSubtype") {
                    "1" => Action::Fly(0., -1.),
                    "2" => Action::Fly(1., 0.),
                    "4" => Action::Fly(0., 1.),
                    _ => Action::Fly(-1., 0.),
                }),
                _ => None,
            };
            // A preset wraps several helper behaviors, often including a
            // visibility set. Treat them all as one effect.
            self.current = Some(Pending {
                depth: p.len() + 1,
                target: 0,
                action,
                out: class == "exit",
                with_previous: a.get("nodeType") == "withEffect",
                duration: 400,
                delay: 0,
                preset,
                emphasis: class == "emph",
                paragraph: false,
            });
        }
        let Some(c) = &mut self.current else {
            return;
        };
        match n {
            "spTgt" if c.target == 0 => c.target = a.get("spid").parse().unwrap_or(0),
            "pRg" if p.last().is_some_and(|s| s == "txEl") => c.paragraph = true,
            "cTn" => {
                if let Ok(ms) = a.get("dur").parse::<u32>()
                    && ms > 1
                {
                    c.duration = ms;
                }
            }
            "cond" if p.last().is_some_and(|s| s == "stCondLst") => {
                if let Ok(ms) = a.get("delay").parse::<u32>() {
                    c.delay = c.delay.max(ms);
                }
            }
            "animEffect" if !c.emphasis => {
                if !c.preset {
                    c.out = a.get("transition") == "out";
                }
                match a.get("filter") {
                    "fade" => c.action = Some(Action::Fade),
                    "slide" | "fly" => c.action = Some(Action::Fly(-1., 0.)),
                    "appear" | "disappear" => {
                        c.out |= a.get("filter") == "disappear";
                        c.action = Some(Action::Appear)
                    }
                    _ => {}
                }
            }
            "animMotion" => c.action = motion(a.get("path")),
            "strVal"
                if !c.preset
                    && p.last().is_some_and(|s| s == "to")
                    && matches!(a.get("val"), "visible" | "hidden") =>
            {
                c.out = a.get("val") == "hidden";
                c.action = Some(Action::Appear);
            }
            _ => {}
        }
    }
}
