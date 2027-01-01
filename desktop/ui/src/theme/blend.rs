//! One theme fading into another: the whole app when another one is chosen,
//! and the piece of chat the settings show it on (GEL-911).

use std::sync::Arc;

use egui::{Color32, Context, Id};

use super::{CodeColors, Colors, FieldTokens, Theme, contrast, motion};
use crate::gradient::Gradients;
use crate::widgets::{lerp, motion::ease_out};

impl Colors {
    /// On the way from `a` to `b`. Between a light and a dark theme what is
    /// written does not fade: half way it would be the page's own grey. It
    /// changes over as soon as the new colour reads better.
    fn between(a: &Self, b: &Self, t: f32) -> Self {
        let bg = lerp(a.bg, b.bg, t);
        let light = |c: &Self| contrast(c.text, Color32::BLACK) > contrast(c.bg, Color32::BLACK);
        let ink = match light(a) == light(b) {
            true => t,
            false => f32::from(u8::from(contrast(b.text, bg) >= contrast(a.text, bg))),
        };
        macro_rules! each {
            ($kind:ident, $a:expr, $b:expr, $t:expr, { $($name:ident),* $(,)? }, { $($rest:tt)* }) => {
                $kind { $($name: lerp($a.$name, $b.$name, $t),)* $($rest)* }
            };
        }
        let row = |a: &[Color32], b: &[Color32], i: usize, t: f32| lerp(a[i], b[i], t);
        each!(Colors, a, b, t, {
            panel, surface, rail, elevated, border, border_strong, rim, edge, accent, accent_ink,
            focus, hover, selected, online, warning, danger, danger_bg, on_danger, live, on_live,
            backdrop, speaking,
        }, {
            bg,
            text: lerp(a.text, b.text, ink),
            muted: lerp(a.muted, b.muted, ink),
            subtle: lerp(a.subtle, b.subtle, ink),
            accent_text: lerp(a.accent_text, b.accent_text, ink),
            online_text: lerp(a.online_text, b.online_text, ink),
            live_text: lerp(a.live_text, b.live_text, ink),
            tiles: std::array::from_fn(|i| row(&a.tiles, &b.tiles, i, t)),
            roles: std::array::from_fn(|i| row(&a.roles, &b.roles, i, t)),
            role_names: std::array::from_fn(|i| row(&a.role_names, &b.role_names, i, ink)),
            code: each!(CodeColors, a.code, b.code, ink, {
                keyword, string, comment, number, function, punctuation,
            }, {}),
        })
    }
}

impl Theme {
    /// The colours on the way from `a` to `b`; what is not a colour is `b`'s.
    pub fn between(a: &Self, b: &Self, t: f32) -> Self {
        let mix = |a: &Theme, b: &Theme| Arc::new(Self::between(a, b, t));
        let page = |own: &Option<Arc<Theme>>, all: &Theme| {
            own.clone().unwrap_or_else(|| Arc::new(all.clone()))
        };
        let fill = |a: crate::gradient::Fill, b: crate::gradient::Fill| a.lerp(b, t).gradient();
        Self {
            definition: b.definition.clone(),
            sidebars: (a.sidebars.is_some() || b.sidebars.is_some())
                .then(|| mix(&page(&a.sidebars, a), &page(&b.sidebars, b))),
            raised: match (&a.raised, &b.raised) {
                (Some(a), Some(b)) => Some(mix(a, b)),
                (_, b) => b.clone(),
            },
            c: Colors::between(&a.c, &b.c, t),
            gradients: Gradients {
                background: fill(a.page_fill(), b.page_fill()),
                sidebar: fill(a.sidebar_fill(), b.sidebar_fill()),
                accent: fill(a.accent_fill(), b.accent_fill()),
            },
            radius: b.radius,
            field: FieldTokens {
                bg: lerp(a.field.bg, b.field.bg, t),
                border: lerp(a.field.border, b.field.border, t),
                border_focus: lerp(a.field.border_focus, b.field.border_focus, t),
                radius: b.field.radius,
            },
            floats: b.floats,
            shadow_1: b.shadow_1,
            shadow_2: b.shadow_2,
            primary_hover: lerp(a.primary_hover, b.primary_hover, t),
            danger_hover: lerp(a.danger_hover, b.danger_hover, t),
        }
    }
}

/// A theme on its way into another.
#[derive(Clone)]
pub struct Blend {
    from: Arc<Theme>,
    to: Arc<Theme>,
    since: f64,
    seconds: f32,
}

impl Blend {
    pub fn resting(theme: Theme) -> Self {
        let theme = Arc::new(theme);
        Self {
            from: theme.clone(),
            to: theme,
            since: 0.0,
            seconds: 0.0,
        }
    }

    /// Where it is going.
    pub fn target(&self) -> &Theme {
        &self.to
    }

    fn progress(&self, ctx: &Context) -> f32 {
        if self.seconds <= 0.0 {
            return 1.0;
        }
        // The moment the frame is shown, half a frame on.
        let now = ctx.input(|i| i.time + f64::from(i.predicted_dt) * 0.5);
        (((now - self.since) as f32) / self.seconds).clamp(0.0, 1.0)
    }

    /// Heads for `to` from where it is now, in `seconds`; at once under
    /// reduced motion.
    pub fn turn(&mut self, ctx: &Context, to: Theme, seconds: f32) {
        *self = Self {
            from: self.at(ctx),
            to: Arc::new(to),
            since: ctx.input(|i| i.time),
            seconds: motion::time(ctx, seconds),
        };
    }

    /// The theme of this frame; asks for the next one until it is there.
    pub fn at(&self, ctx: &Context) -> Arc<Theme> {
        let t = self.progress(ctx);
        if t >= 1.0 {
            return self.to.clone();
        }
        ctx.request_repaint();
        Arc::new(Theme::between(&self.from, &self.to, ease_out(t)))
    }
}

fn id() -> Id {
    Id::unique("gelabber-theme-blend")
}

/// Makes `theme` the app's, fading there from the one it shows. [`step`]
/// takes it further in every frame.
pub fn fade_to(ctx: &Context, theme: Theme) {
    let mut blend = running(ctx).unwrap_or_else(|| Blend::resting((*Theme::of(ctx)).clone()));
    blend.turn(ctx, theme, motion::THEME);
    ctx.data_mut(|d| d.insert_temp(id(), Some(blend)));
    step(ctx);
}

fn running(ctx: &Context) -> Option<Blend> {
    ctx.data(|d| d.get_temp::<Option<Blend>>(id())).flatten()
}

/// Forgets a fade: another theme was installed directly.
pub(super) fn stop(ctx: &Context) {
    if running(ctx).is_some() {
        ctx.data_mut(|d| d.insert_temp(id(), None::<Blend>));
    }
}

/// The next frame of a theme that fades in; once a frame, before the pages
/// draw.
pub fn step(ctx: &Context) {
    let Some(blend) = running(ctx) else { return };
    let done = blend.progress(ctx) >= 1.0;
    super::install(ctx, blend.at(ctx));
    if done {
        stop(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::settings::prefs::{self, Motion};

    /// The colour of the page in each of `count` frames at 60 a second.
    fn frames(motion: Motion, count: usize) -> Vec<Color32> {
        let ctx = Context::default();
        prefs::update(&ctx, |p| p.motion = motion);
        let mut seen = Vec::new();
        for i in 0..count {
            let input = egui::RawInput {
                time: Some(i as f64 / 60.0),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                match i {
                    0 => crate::theme::set(ui.ctx(), Theme::dark()),
                    1 => fade_to(ui.ctx(), Theme::light()),
                    _ => step(ui.ctx()),
                }
                seen.push(Theme::of(ui.ctx()).c.bg);
            });
            out.textures_delta.clear();
        }
        seen.dedup();
        seen
    }

    /// GEL-911: another theme fades in over the whole app, and stands there
    /// at once under reduced motion.
    #[test]
    fn a_chosen_theme_fades_in() {
        let _config = crate::platform::paths::testing::TempConfig::new("theme-fade");
        let (dark, light) = (Theme::dark().c.bg, Theme::light().c.bg);
        let seen = frames(Motion::Full, 20);
        assert_eq!((seen[0], *seen.last().unwrap()), (dark, light));
        assert!(seen.len() > 5, "{seen:?}");
        assert!(seen.windows(2).all(|two| two[0].r() <= two[1].r()));
        assert_eq!(frames(Motion::Reduce, 3), [dark, light]);
    }

    /// Text stays readable on the page all the way from dark to light.
    #[test]
    fn text_is_readable_in_every_frame_of_a_fade() {
        let (dark, light) = (Theme::dark(), Theme::light());
        for (a, b) in [(&dark, &light), (&light, &dark)] {
            for i in 0..=40 {
                let c = Theme::between(a, b, i as f32 / 40.0).c;
                let ratio = contrast(c.text, c.bg);
                assert!(ratio >= 3.5, "{i}: {ratio}");
            }
        }
    }

    /// Text on the page keeps the target's palette of what floats and of the
    /// sidebars at the end.
    #[test]
    fn a_fade_ends_in_the_theme_itself() {
        let [a, b] = [Theme::light(), Theme::dark()];
        assert_eq!(Theme::between(&a, &b, 1.0).c, b.c);
        assert_eq!(Theme::between(&a, &b, 0.0).c, a.c);
        assert_eq!(Theme::between(&a, &b, 0.5).definition, b.definition);
    }
}
