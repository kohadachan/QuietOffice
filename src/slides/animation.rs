use super::{Deck, Slide, View};
use std::time::Instant;
pub(crate) const MAX_EFFECTS: usize = 128;

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Appear,
    Fade,
    Fly(f32, f32),
    Move(f32, f32),
}
#[derive(Clone, Copy)]
pub(crate) struct Effect {
    pub target: u32,
    pub action: Action,
    pub out: bool,
    pub start: u32,
    pub duration: u32,
}
pub(crate) struct Playback {
    pub page: usize,
    pub ms: u32,
    pub end: u32,
    since: Instant,
}
impl Slide {
    pub fn schedule(&mut self, mut effect: Effect, with_previous: bool) {
        if effect.target == 0 || self.effects.len() >= MAX_EFFECTS {
            self.omitted = true;
            return;
        }
        // Click steps are played automatically with a short pause.
        let base = if with_previous {
            self.effects.last().map_or(0, |e| e.start)
        } else {
            self.end_time() + 160
        };
        effect.start = base + effect.start.min(5000);
        effect.duration = if matches!(effect.action, Action::Appear) {
            1
        } else {
            effect.duration.clamp(1, 10000)
        };
        self.effects.push(effect);
    }
    fn end_time(&self) -> u32 {
        self.effects
            .iter()
            .map(|e| e.start + e.duration)
            .max()
            .unwrap_or(0)
    }
    // Return opacity and translation in fractions of slide width and height.
    pub fn frame(&self, target: u32, ms: u32) -> (f32, f32, f32) {
        let (mut opacity, mut x, mut y) = (1., 0., 0.);
        let mut fly = (0., 0.);
        for (index, e) in self
            .effects
            .iter()
            .filter(|e| e.target == target)
            .enumerate()
        {
            if ms < e.start {
                if index == 0 && !e.out && !matches!(e.action, Action::Move(..)) {
                    opacity = 0.;
                }
                continue;
            }
            let t = ((ms - e.start) as f32 / e.duration as f32).min(1.);
            let show = if e.out { 1. - t } else { t };
            // Re-entry starts back at the object, preserving intentional motion paths.
            if !e.out && !matches!(e.action, Action::Move(..)) {
                fly = (0., 0.);
            }
            match e.action {
                Action::Appear => opacity = if e.out { 0. } else { 1. },
                Action::Fade => opacity = show,
                Action::Fly(dx, dy) => {
                    opacity = if show == 0. { 0. } else { 1. };
                    fly = (dx * (1. - show), dy * (1. - show));
                }
                Action::Move(dx, dy) => {
                    x += dx * t;
                    y += dy * t;
                }
            }
        }
        (opacity, x + fly.0, y + fly.1)
    }
}
impl Deck {
    pub fn current(&self, v: &View) -> usize {
        v.y.hit(v.y.page.min(self.h * self.scale(v)) * 0.5)
            .unwrap_or(self.pages.len() - 1)
    }
    pub fn play(&mut self, v: &mut View) -> bool {
        let page = self.current(v);
        let end = self.pages[page].end_time();
        if end == 0 {
            return false;
        }
        self.selection = None;
        v.message.clear();
        self.playback = Some(Playback {
            page,
            ms: 0,
            end,
            since: Instant::now(),
        });
        true
    }
    pub fn tick(&mut self) -> bool {
        let Some(p) = &mut self.playback else {
            return false;
        };
        p.ms = p.since.elapsed().as_millis().min(p.end as u128) as u32;
        p.ms < p.end
    }
}
