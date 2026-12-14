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
    pub tint: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
}

impl Theme {
    pub fn from_preferences(p: &crate::preferences::Preferences) -> Self {
        let mut t = Self::new(p.dark);
        t.radius = p.corners.radius();
        if p.material != crate::preferences::Material::Solid {
            t.surface = t.panel.opacity(f32::from(p.opacity) / 100.);
            t.bg = t.bg.opacity((f32::from(p.opacity) / 100. + 0.05).min(0.98));
        }
        t
    }
    pub fn new(dark: bool) -> Self {
        let color = |night, day| rgb(if dark { night } else { day }).into();
        Self {
            radius: 6.,
            surface: color(0x211c19, 0xfffcf7),
            dark,
            bg: color(0x191513, 0xfbf6ee),
            panel: color(0x211c19, 0xfffcf7),
            raised: color(0x302721, 0xf6ecdf),
            line: color(0x40342b, 0xe5d6c5),
            text: color(0xf5ebe0, 0x302118),
            muted: color(0xbbab9c, 0x705c4d),
            accent: color(0xe6a15c, 0x994708),
            tint: color(0x412c1d, 0xffe6cd),
            danger: color(0xff918a, 0xad382e),
            warning: color(0xf5cd73, 0x825700),
        }
    }
}
