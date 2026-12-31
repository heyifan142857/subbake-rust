use crate::{
    preferences::{Material, Preferences},
    themes::{Palette, family},
};
use gpui::{Hsla, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
    pub radius: f32,
    pub surface: Hsla,
    pub dark: bool,
    pub bg: Hsla,
    pub panel: Hsla,
    pub raised: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub tint: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub popover: Hsla,
    pub inset: Hsla,
    pub glass: bool,
    pub control_h: f32,
    pub row_h: f32,
    pub setting_row_h: f32,
    pub pace_scale: f32,
}

fn from_palette(pal: Palette) -> Theme {
    let color = |v: u32| -> Hsla { rgb(v).into() };
    let panel = color(pal.panel);
    Theme {
        radius: 6.,
        surface: color(pal.surface),
        dark: true,
        bg: color(pal.bg),
        panel,
        raised: color(pal.raised),
        line: color(pal.line),
        text: color(pal.text),
        muted: color(pal.muted),
        accent: color(pal.accent),
        on_accent: color(pal.on_accent),
        tint: color(pal.tint),
        danger: color(pal.danger),
        warning: color(pal.warning),
        popover: panel,
        inset: panel,
        glass: false,
        control_h: 34.,
        row_h: 29.,
        setting_row_h: 54.,
        pace_scale: 1.,
    }
}

impl Theme {
    #[cfg(test)]
    pub fn from_preferences(p: &Preferences) -> Self {
        Self::from_preferences_with(p, p.dark)
    }
    pub fn from_preferences_with(p: &Preferences, dark: bool) -> Self {
        let fam = family(&p.theme);
        let pal = if dark { fam.dark } else { fam.light };
        let mut t = from_palette(pal);
        t.dark = dark;
        t.radius = f32::from(p.ui_radius.min(14));
        t.pace_scale = p.pace_factor();
        match p.row_size.as_str() {
            "compact" => {
                t.control_h = 30.;
                t.row_h = 25.;
                t.setting_row_h = 46.;
            }
            "spacious" => {
                t.control_h = 36.;
                t.row_h = 33.;
                t.setting_row_h = 62.;
            }
            _ => {}
        }
        if p.material != Material::Solid {
            t.glass = true;
            let alpha = |c: Hsla, a: f32| Hsla { a, ..c };
            let ground = f32::from(p.opacity) / 100.;
            t.bg = alpha(t.bg, ground);
            t.surface = t.bg;
            t.panel = t.bg;
            t.raised = alpha(t.raised, if dark { 0.38 } else { 0.5 });
            t.tint = alpha(t.tint, if dark { 0.58 } else { 0.68 });
            t.line = alpha(t.line, ground + (1. - ground) * 0.2);
            t.popover = alpha(rgb(pal.panel).into(), 1.);
            t.inset = alpha(rgb(pal.panel).into(), 0.);
        }
        t
    }
    pub fn new(dark: bool) -> Self {
        let bake = family("bake");
        let mut t = from_palette(if dark { bake.dark } else { bake.light });
        t.dark = dark;
        t
    }
}

#[cfg(test)]
fn linear_channel(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
fn luminance(c: Hsla) -> f32 {
    let r = c.to_rgb();
    0.2126 * linear_channel(r.r) + 0.7152 * linear_channel(r.g) + 0.0722 * linear_channel(r.b)
}

#[cfg(test)]
pub(crate) fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn solid_bake_colors_stay_exact() {
    let p = Preferences::default();
    let t = Theme::from_preferences(&p);
    let base = Theme::new(true);
    assert_eq!(t.bg.a, 1.);
    assert_eq!(t.bg.to_rgb().b.to_bits(), base.bg.to_rgb().b.to_bits());
    assert_eq!(
        t.accent.to_rgb().g.to_bits(),
        base.accent.to_rgb().g.to_bits()
    );
    assert_eq!(
        t.on_accent.to_rgb().r.to_bits(),
        base.on_accent.to_rgb().r.to_bits()
    );
    assert_eq!(t.radius, 6.);
    assert_eq!(t.pace_scale, 1.);
}

#[test]
fn non_bake_family_builds_and_keeps_opaque_popover() {
    let mut p = Preferences {
        theme: "celadon".into(),
        ..Preferences::default()
    };
    let t = Theme::from_preferences_with(&p, true);
    assert_ne!(t.accent, Theme::new(true).accent);
    assert_eq!(t.popover.a, 1.);
    p.material = Material::Frosted;
    let glass = Theme::from_preferences_with(&p, false);
    assert!(glass.glass);
    assert_eq!(glass.popover.a, 1.);
}

#[test]
fn translucent_tokens_follow_opacity_without_floor() {
    for dark in [true, false] {
        for opacity in [0u8, 10, 40, 55, 86, 100] {
            let p = Preferences {
                material: Material::Transparent,
                dark,
                opacity,
                ..Preferences::default()
            };
            let mut p = p;
            p.normalize();
            let t = Theme::from_preferences_with(&p, dark);
            assert!((t.bg.a - f32::from(opacity) / 100.).abs() < 0.001);
            assert_eq!(t.surface.a, t.bg.a);
            assert_eq!(t.panel.a, t.bg.a);
            assert_eq!(t.popover.a, 1.);
            assert_eq!(t.inset.a, 0.);
            assert!(t.glass);
        }
    }
}
