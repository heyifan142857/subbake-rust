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
            bg: color(0x151719, 0xf6f8fa),
            panel: color(0x1c1f22, 0xffffff),
            raised: color(0x292e33, 0xf0f4f7),
            line: color(0x303438, 0xdce3e9),
            text: color(0xe9ecee, 0x16222c),
            muted: color(0xa0a8b0, 0x586777),
            accent: color(0x71e1c2, 0x00725c),
            tint: color(0x1d3330, 0xdaf4eb),
            danger: color(0xff918a, 0xad382e),
            warning: color(0xefbc72, 0x995110),
        }
    }
}
