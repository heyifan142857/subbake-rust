use gpui::{Hsla, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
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
    pub fn new(dark: bool) -> Self {
        let color = |night, day| rgb(if dark { night } else { day }).into();
        Self {
            dark,
            bg: color(0x12161b, 0xf6f8fa),
            panel: color(0x1a1f26, 0xffffff),
            raised: color(0x242a33, 0xf0f4f7),
            line: color(0x303944, 0xdce3e9),
            text: color(0xedf1f5, 0x16222c),
            muted: color(0x9ba9b9, 0x586777),
            accent: color(0x6cdebd, 0x00725c),
            tint: color(0x1c3935, 0xdaf4eb),
            danger: color(0xff918a, 0xad382e),
            warning: color(0xefbc72, 0x995110),
        }
    }
}
