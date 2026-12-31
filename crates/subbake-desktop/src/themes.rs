#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub panel: u32,
    pub raised: u32,
    pub line: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub tint: u32,
    pub danger: u32,
    pub warning: u32,
    pub on_accent: u32,
}

pub struct ThemeFamily {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub dark: Palette,
    pub light: Palette,
}

pub static BUILTIN_FAMILIES: &[ThemeFamily] = &[
    ThemeFamily {
        id: "bake",
        name: "Bake",
        description: "Original toasted brown and amber palette.",
        dark: Palette {
            bg: 0x191513,
            surface: 0x211c19,
            panel: 0x211c19,
            raised: 0x302721,
            line: 0x40342b,
            text: 0xf5ebe0,
            muted: 0xbbab9c,
            accent: 0xe6a15c,
            tint: 0x412c1d,
            danger: 0xff918a,
            warning: 0xf5cd73,
            on_accent: 0x281608,
        },
        light: Palette {
            bg: 0xfbf6ee,
            surface: 0xfffcf7,
            panel: 0xfffcf7,
            raised: 0xf6ecdf,
            line: 0xe5d6c5,
            text: 0x302118,
            muted: 0x705c4d,
            accent: 0x994708,
            tint: 0xffe6cd,
            danger: 0xad382e,
            warning: 0x825700,
            on_accent: 0xffffff,
        },
    },
    ThemeFamily {
        id: "celadon",
        name: "Celadon",
        description: "Pine glaze dark and mist-jade light with celadon green.",
        dark: Palette {
            bg: 0x111a16,
            surface: 0x18241e,
            panel: 0x18241e,
            raised: 0x223129,
            line: 0x33473c,
            text: 0xe9f3ec,
            muted: 0xa6beb0,
            accent: 0x8ccfa6,
            tint: 0x1e3b2b,
            danger: 0xf08a82,
            warning: 0xe5c675,
            on_accent: 0x0f2418,
        },
        light: Palette {
            bg: 0xf1f7f2,
            surface: 0xe6f0e9,
            panel: 0xe6f0e9,
            raised: 0xd7e6dc,
            line: 0xbfd4c6,
            text: 0x172b20,
            muted: 0x4b6a58,
            accent: 0x1f6e47,
            tint: 0xd4ecdc,
            danger: 0xb3342c,
            warning: 0x735600,
            on_accent: 0xffffff,
        },
    },
    ThemeFamily {
        id: "ink",
        name: "Ink & Seal",
        description: "Sumi charcoal and rice paper with cinnabar seal red.",
        dark: Palette {
            bg: 0x131314,
            surface: 0x1b1b1d,
            panel: 0x1b1b1d,
            raised: 0x27272b,
            line: 0x3c3c42,
            text: 0xf2ede5,
            muted: 0xb0aaa1,
            accent: 0xe66b52,
            tint: 0x361e1a,
            danger: 0xff8b85,
            warning: 0xe8c46d,
            on_accent: 0x1f0e09,
        },
        light: Palette {
            bg: 0xf8f6f1,
            surface: 0xefede7,
            panel: 0xefede7,
            raised: 0xe4e1d9,
            line: 0xcfcbc1,
            text: 0x1e1d1b,
            muted: 0x5c5953,
            accent: 0xb32f1d,
            tint: 0xf8e4dd,
            danger: 0xb32824,
            warning: 0x7a5400,
            on_accent: 0xffffff,
        },
    },
    ThemeFamily {
        id: "rosewood",
        name: "Rosewood",
        description: "Plum timber dark and dusty rose paper light.",
        dark: Palette {
            bg: 0x171115,
            surface: 0x20171e,
            panel: 0x20171e,
            raised: 0x2c202b,
            line: 0x443143,
            text: 0xf5e9f0,
            muted: 0xc1a9b8,
            accent: 0xe89ab8,
            tint: 0x412337,
            danger: 0xff828c,
            warning: 0xebc674,
            on_accent: 0x2b1020,
        },
        light: Palette {
            bg: 0xfaf3f6,
            surface: 0xf2e7ec,
            panel: 0xf2e7ec,
            raised: 0xe8d8e0,
            line: 0xd7c1cd,
            text: 0x2c1823,
            muted: 0x725363,
            accent: 0xa53b64,
            tint: 0xf4d6e2,
            danger: 0xb12736,
            warning: 0x7a5300,
            on_accent: 0xffffff,
        },
    },
];

pub fn family(id: &str) -> &'static ThemeFamily {
    BUILTIN_FAMILIES
        .iter()
        .find(|f| f.id == id)
        .unwrap_or(&BUILTIN_FAMILIES[0])
}

#[test]
fn all_builtin_palettes_pass_wcag_contrast() {
    for fam in BUILTIN_FAMILIES {
        for pal in [fam.dark, fam.light] {
            let pairs = [
                (pal.text, pal.bg),
                (pal.text, pal.raised),
                (pal.muted, pal.bg),
                (pal.muted, pal.raised),
                (pal.accent, pal.bg),
                (pal.accent, pal.panel),
                (pal.accent, pal.tint),
                (pal.on_accent, pal.accent),
                (pal.danger, pal.bg),
                (pal.warning, pal.bg),
            ];
            for (a, b) in pairs {
                let ratio = crate::theme::contrast_ratio(gpui::rgb(a).into(), gpui::rgb(b).into());
                assert!(
                    ratio >= 4.5,
                    "{} palette pair {a:x}/{b:x} ratio {ratio:.2}",
                    fam.id
                );
            }
        }
    }
}

#[test]
fn bake_palette_matches_legacy_hex_values() {
    let bake = family("bake");
    assert_eq!(bake.dark.bg, 0x191513);
    assert_eq!(bake.dark.accent, 0xe6a15c);
    assert_eq!(bake.light.bg, 0xfbf6ee);
    assert_eq!(bake.light.accent, 0x994708);
    assert_eq!(family("unknown-id").id, "bake");
}
