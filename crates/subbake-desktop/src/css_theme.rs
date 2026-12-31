use crate::theme::Theme;
use gpui::{Hsla, Rgba};
use std::{collections::HashMap, path::PathBuf};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct CssOverrides {
    pub bg: Option<Hsla>,
    pub surface: Option<Hsla>,
    pub panel: Option<Hsla>,
    pub raised: Option<Hsla>,
    pub line: Option<Hsla>,
    pub text: Option<Hsla>,
    pub muted: Option<Hsla>,
    pub accent: Option<Hsla>,
    pub on_accent: Option<Hsla>,
    pub tint: Option<Hsla>,
    pub danger: Option<Hsla>,
    pub warning: Option<Hsla>,
    pub popover: Option<Hsla>,
    pub radius: Option<f32>,
    pub surface_alpha: Option<f32>,
    pub font_family: Option<String>,
    pub font_scale: Option<u16>,
    pub subtitle_font_family: Option<String>,
    pub subtitle_size: Option<u8>,
}

impl CssOverrides {
    pub fn apply(&self, t: &mut Theme) {
        if let Some(v) = self.bg {
            t.bg = v;
        }
        if let Some(v) = self.surface {
            t.surface = v;
        }
        if let Some(v) = self.panel {
            t.panel = v;
        }
        if let Some(v) = self.raised {
            t.raised = v;
        }
        if let Some(v) = self.line {
            t.line = v;
        }
        if let Some(v) = self.text {
            t.text = v;
        }
        if let Some(v) = self.muted {
            t.muted = v;
        }
        if let Some(v) = self.accent {
            t.accent = v;
        }
        if let Some(v) = self.on_accent {
            t.on_accent = v;
        }
        if let Some(v) = self.tint {
            t.tint = v;
        }
        if let Some(v) = self.danger {
            t.danger = v;
        }
        if let Some(v) = self.warning {
            t.warning = v;
        }
        if let Some(v) = self.popover {
            t.popover = v;
        }
        if let Some(a) = self.surface_alpha {
            t.bg.a = a;
            t.surface.a = a;
            t.panel.a = a;
        }
        if let Some(r) = self.radius {
            t.radius = r;
        }
    }

    pub fn active_count(&self) -> usize {
        let fields = [
            self.bg.is_some(),
            self.surface.is_some(),
            self.panel.is_some(),
            self.raised.is_some(),
            self.line.is_some(),
            self.text.is_some(),
            self.muted.is_some(),
            self.accent.is_some(),
            self.on_accent.is_some(),
            self.tint.is_some(),
            self.danger.is_some(),
            self.warning.is_some(),
            self.popover.is_some(),
            self.radius.is_some(),
            self.surface_alpha.is_some(),
            self.font_family.is_some(),
            self.font_scale.is_some(),
            self.subtitle_font_family.is_some(),
            self.subtitle_size.is_some(),
        ];
        fields.into_iter().filter(|v| *v).count()
    }

    pub fn merge(&mut self, other: &CssOverrides) {
        macro_rules! merge_fields {
            ($($f:ident),*) => {
                $(if other.$f.is_some() { self.$f = other.$f.clone(); })*
            };
        }
        merge_fields!(
            bg,
            surface,
            panel,
            raised,
            line,
            text,
            muted,
            accent,
            on_accent,
            tint,
            danger,
            warning,
            popover,
            radius,
            surface_alpha,
            font_family,
            font_scale,
            subtitle_font_family,
            subtitle_size
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Bg,
    Surface,
    Panel,
    Raised,
    Line,
    Text,
    Muted,
    Accent,
    OnAccent,
    Tint,
    Danger,
    Warning,
    Popover,
}

fn set_color(out: &mut CssOverrides, field: Field, color: Hsla) {
    match field {
        Field::Bg => out.bg = Some(color),
        Field::Surface => out.surface = Some(color),
        Field::Panel => out.panel = Some(color),
        Field::Raised => out.raised = Some(color),
        Field::Line => out.line = Some(color),
        Field::Text => out.text = Some(color),
        Field::Muted => out.muted = Some(color),
        Field::Accent => out.accent = Some(color),
        Field::OnAccent => out.on_accent = Some(color),
        Field::Tint => out.tint = Some(color),
        Field::Danger => out.danger = Some(color),
        Field::Warning => out.warning = Some(color),
        Field::Popover => out.popover = Some(color),
    }
}

fn var_color_field(name: &str) -> Option<Field> {
    match name {
        "bg" | "background" | "background-color" | "app-bg" => Some(Field::Bg),
        "surface" | "surface-bg" | "header-bg" => Some(Field::Surface),
        "panel" | "panel-bg" | "sidebar" | "sidebar-bg" => Some(Field::Panel),
        "raised" | "raised-bg" | "card-bg" | "control-bg" => Some(Field::Raised),
        "line" | "border" | "border-color" => Some(Field::Line),
        "text" | "foreground" | "text-color" | "fg" => Some(Field::Text),
        "muted" | "muted-color" | "muted-foreground" => Some(Field::Muted),
        "accent" | "accent-color" => Some(Field::Accent),
        "on-accent" | "accent-text" | "primary-text" => Some(Field::OnAccent),
        "tint" | "selected-bg" | "selection" => Some(Field::Tint),
        "danger" | "error" | "danger-color" => Some(Field::Danger),
        "warning" | "warning-color" => Some(Field::Warning),
        "popover" | "popover-bg" | "menu-bg" => Some(Field::Popover),
        _ => None,
    }
}

fn selector_field(selector: &str) -> Option<Field> {
    match selector {
        ".bg" | ".background" | ".app-bg" => Some(Field::Bg),
        ".panel" | ".sidebar" | ".sidebar-bg" => Some(Field::Panel),
        ".surface" => Some(Field::Surface),
        ".raised" | ".card" | ".control" | ".button" => Some(Field::Raised),
        ".line" | ".border" => Some(Field::Line),
        ".text" => Some(Field::Text),
        ".muted" => Some(Field::Muted),
        ".accent" => Some(Field::Accent),
        ".tint" | ".selected" | ".selection" => Some(Field::Tint),
        ".danger" => Some(Field::Danger),
        ".warning" => Some(Field::Warning),
        ".popover" | ".menu" => Some(Field::Popover),
        _ => None,
    }
}

fn strip_comments(input: &str) -> Result<String, String> {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == q {
                quote = None;
            }
            continue;
        }
        if c == '\'' || c == '"' {
            quote = Some(c);
            out.push(c);
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut closed = false;
            while let Some(x) = chars.next() {
                if x == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err("Unterminated CSS comment (/* ... */)".into());
            }
            continue;
        }
        out.push(c);
    }
    Ok(out)
}

fn split_rules(src: &str) -> Result<Vec<(String, String)>, String> {
    let mut rules = Vec::new();
    let mut last = 0usize;
    let mut in_str: Option<u8> = None;
    let mut escaped = false;
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            in_str = Some(b);
            i += 1;
            continue;
        }
        if b == b'{' {
            let selector = src[last..i].trim().to_owned();
            let mut depth = 1usize;
            let mut j = i + 1;
            let mut q2: Option<u8> = None;
            while j < bytes.len() && depth > 0 {
                let c = bytes[j];
                if let Some(q) = q2 {
                    if c == b'\\' {
                        j += 2;
                        continue;
                    }
                    if c == q {
                        q2 = None;
                    }
                } else if c == b'\'' || c == b'"' {
                    q2 = Some(c);
                } else if c == b'{' {
                    depth += 1;
                } else if c == b'}' {
                    depth -= 1;
                }
                j += 1;
            }
            if depth != 0 {
                return Err(format!("Unclosed rule block for selector `{selector}`"));
            }
            if !selector.is_empty() {
                rules.push((selector, src[i + 1..j - 1].to_owned()));
            }
            last = j;
            i = j;
            continue;
        }
        i += 1;
    }
    if !src[last..].trim().is_empty() {
        return Err("CSS text outside a selector block (expected `{ ... }`)".into());
    }
    Ok(rules)
}

fn split_declarations(body: &str) -> Vec<(String, String)> {
    let mut segments = Vec::new();
    let mut start = 0usize;
    let mut parens = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (idx, c) in body.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' => parens += 1,
            ')' => parens = parens.saturating_sub(1),
            ';' if parens == 0 => {
                segments.push(&body[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    segments.push(&body[start..]);
    let mut out = Vec::new();
    for seg in segments {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        if let Some((prop, val)) = seg.split_once(':') {
            out.push((prop.trim().to_owned(), val.trim().to_owned()));
        }
    }
    out
}

fn expand_vars(
    input: &str,
    vars: &HashMap<String, String>,
    depth: usize,
) -> Result<String, String> {
    if depth > 16 {
        return Err("CSS variable reference too deep".into());
    }
    let mut out = String::new();
    let mut rest = input;
    while let Some(pos) = rest.find("var(") {
        out.push_str(&rest[..pos]);
        let open = pos + 3;
        let mut depth_p = 1usize;
        let bytes = rest.as_bytes();
        let mut j = open + 1;
        while j < bytes.len() && depth_p > 0 {
            match bytes[j] {
                b'(' => depth_p += 1,
                b')' => depth_p -= 1,
                _ => {}
            }
            j += 1;
        }
        if depth_p != 0 {
            return Err("Unclosed var(...) in CSS value".into());
        }
        let inner = &rest[open + 1..j - 1];
        let (name_part, fallback) = match inner.split_once(',') {
            Some((n, fb)) => (n.trim(), Some(fb.trim())),
            None => (inner.trim(), None),
        };
        let key = name_part.trim_start_matches('-');
        if let Some(v) = vars.get(key) {
            out.push_str(&expand_vars(v, vars, depth + 1)?);
        } else if let Some(fb) = fallback {
            out.push_str(&expand_vars(fb, vars, depth + 1)?);
        } else {
            return Err(format!("Undefined CSS variable `{name_part}`"));
        }
        rest = &rest[j..];
    }
    out.push_str(rest);
    Ok(out)
}

fn parse_channel(s: &str) -> Result<f32, String> {
    let s = s.trim();
    if let Some(p) = s.strip_suffix('%') {
        let v: f32 = p.trim().parse().map_err(|_| format!("Bad channel `{s}`"))?;
        Ok((v / 100.).clamp(0., 1.))
    } else {
        let v: f32 = s.parse().map_err(|_| format!("Bad channel `{s}`"))?;
        Ok((v / 255.).clamp(0., 1.))
    }
}

fn parse_alpha(s: &str) -> Result<f32, String> {
    let s = s.trim();
    if let Some(p) = s.strip_suffix('%') {
        let v: f32 = p.trim().parse().map_err(|_| format!("Bad alpha `{s}`"))?;
        Ok((v / 100.).clamp(0., 1.))
    } else {
        let v: f32 = s.parse().map_err(|_| format!("Bad alpha `{s}`"))?;
        Ok(v.clamp(0., 1.))
    }
}

pub fn parse_color(value: &str) -> Result<Hsla, String> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("transparent") {
        return Ok(Hsla {
            a: 0.,
            ..Hsla::default()
        });
    }
    let named = match v.to_ascii_lowercase().as_str() {
        "black" => Some(0x000000),
        "white" => Some(0xffffff),
        "red" => Some(0xff0000),
        "green" => Some(0x008000),
        "blue" => Some(0x0000ff),
        "orange" => Some(0xffa500),
        "yellow" => Some(0xffff00),
        "teal" => Some(0x008080),
        "coral" => Some(0xff7f50),
        "tomato" => Some(0xff6347),
        "salmon" => Some(0xfa8072),
        "gold" => Some(0xffd700),
        "ivory" => Some(0xfffff0),
        "linen" => Some(0xfaf0e6),
        "brown" => Some(0xa52a2a),
        "maroon" => Some(0x800000),
        "crimson" => Some(0xdc143c),
        "gray" | "grey" => Some(0x808080),
        _ => None,
    };
    if let Some(hex) = named {
        return Ok(gpui::rgb(hex).into());
    }
    if let Some(hex) = v.strip_prefix('#') {
        let packed = match hex.len() {
            3 => {
                let n = u32::from_str_radix(hex, 16).map_err(|_| format!("Bad hex color `{v}`"))?;
                let r = ((n >> 8) & 0xf) * 17;
                let g = ((n >> 4) & 0xf) * 17;
                let b = (n & 0xf) * 17;
                (r << 24) | (g << 16) | (b << 8) | 0xff
            }
            4 => {
                let n = u32::from_str_radix(hex, 16).map_err(|_| format!("Bad hex color `{v}`"))?;
                let r = ((n >> 12) & 0xf) * 17;
                let g = ((n >> 8) & 0xf) * 17;
                let b = ((n >> 4) & 0xf) * 17;
                let a = (n & 0xf) * 17;
                (r << 24) | (g << 16) | (b << 8) | a
            }
            6 => {
                (u32::from_str_radix(hex, 16).map_err(|_| format!("Bad hex color `{v}`"))?) << 8
                    | 0xff
            }
            8 => u32::from_str_radix(hex, 16).map_err(|_| format!("Bad hex color `{v}`"))?,
            _ => {
                return Err(format!(
                    "Hex color must be #rgb, #rgba, #rrggbb or #rrggbbaa: `{v}`"
                ));
            }
        };
        return Ok(gpui::rgba(packed).into());
    }
    let lower = v.to_ascii_lowercase();
    if let Some((name, rest)) = lower.split_once('(') {
        let inner = rest
            .strip_suffix(')')
            .ok_or_else(|| format!("Missing `)` in color `{v}`"))?;
        let normalized = inner.replace('/', ",");
        let args: Vec<&str> = normalized
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        match name.trim() {
            "rgb" | "rgba" if args.len() >= 3 => {
                let r = parse_channel(args[0])?;
                let g = parse_channel(args[1])?;
                let b = parse_channel(args[2])?;
                let a = if args.len() >= 4 {
                    parse_alpha(args[3])?
                } else {
                    1.
                };
                return Ok(Rgba { r, g, b, a }.into());
            }
            "hsl" | "hsla" if args.len() >= 3 => {
                let h_raw = args[0].trim_end_matches("deg").trim();
                let h_deg: f32 = h_raw.parse().map_err(|_| format!("Bad hue in `{v}`"))?;
                let s = parse_alpha(args[1])?;
                let l = parse_alpha(args[2])?;
                let a = if args.len() >= 4 {
                    parse_alpha(args[3])?
                } else {
                    1.
                };
                let h = h_deg.rem_euclid(360.) / 360.;
                return Ok(gpui::hsla(h, s, l, a));
            }
            _ => {}
        }
    }
    Err(format!("Unsupported CSS color `{v}`"))
}

fn parse_px(value: &str) -> Result<f32, String> {
    let s = value.trim().trim_end_matches("px").trim();
    s.parse::<f32>()
        .map_err(|_| format!("Expected px length, got `{value}`"))
}

fn parse_font_size_scale(value: &str) -> Result<u16, String> {
    let v = value.trim();
    if let Some(p) = v.strip_suffix('%') {
        let pct: f32 = p
            .trim()
            .parse()
            .map_err(|_| format!("Bad font-size `{value}`"))?;
        return Ok(pct.round().clamp(80., 130.) as u16);
    }
    let px = parse_px(v)?;
    Ok((px / 16. * 100.).round().clamp(80., 130.) as u16)
}

fn parse_font_family(value: &str) -> String {
    let first = value.split(',').next().unwrap_or(value).trim();
    first
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .to_owned()
}

fn parse_surface_alpha(value: &str) -> Result<f32, String> {
    parse_alpha(value)
}

fn apply_variable(
    out: &mut CssOverrides,
    name: &str,
    raw_value: &str,
    vars: &HashMap<String, String>,
    warnings: &mut Vec<String>,
) {
    let Ok(value) = expand_vars(raw_value, vars, 0) else {
        warnings.push(format!("Could not resolve value for `--{name}`"));
        return;
    };
    if let Some(field) = var_color_field(name) {
        match parse_color(&value) {
            Ok(c) => set_color(out, field, c),
            Err(e) => warnings.push(e),
        }
        return;
    }
    match name {
        "radius" | "control-radius" => match parse_px(&value) {
            Ok(px) => out.radius = Some(px.clamp(0., 24.)),
            Err(e) => warnings.push(e),
        },
        "surface-alpha" | "surface-opacity" | "opacity" => match parse_surface_alpha(&value) {
            Ok(a) => out.surface_alpha = Some(a.clamp(0.3, 1.)),
            Err(e) => warnings.push(e),
        },
        "font-family" | "ui-font" => {
            let fam = parse_font_family(&value);
            if !fam.is_empty() {
                out.font_family = Some(fam);
            }
        }
        "subtitle-font-family" | "subtitle-font" => {
            let fam = parse_font_family(&value);
            if !fam.is_empty() {
                out.subtitle_font_family = Some(fam);
            }
        }
        "font-scale" | "text-scale" => match parse_font_size_scale(&value) {
            Ok(s) => out.font_scale = Some(s),
            Err(e) => warnings.push(e),
        },
        "subtitle-size" => match parse_px(&value) {
            Ok(px) => out.subtitle_size = Some(px.round().clamp(12., 24.) as u8),
            Err(e) => warnings.push(e),
        },
        _ => {} // arbitrary custom property available for var() references
    }
}

pub fn parse_css(source: &str) -> Result<(CssOverrides, Vec<String>), String> {
    let cleaned = strip_comments(source)?;
    let rules = split_rules(&cleaned)?;
    let mut vars = HashMap::new();
    for (_, body) in &rules {
        for (prop, val) in split_declarations(body) {
            if let Some(key) = prop.strip_prefix("--") {
                vars.insert(key.trim().to_owned(), val);
            }
        }
    }
    let mut warnings = Vec::new();
    let mut out = CssOverrides::default();
    for (name, raw) in &vars {
        apply_variable(&mut out, name, raw, &vars, &mut warnings);
    }
    for (selector_text, body) in &rules {
        for selector in selector_text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let lower = selector.to_ascii_lowercase();
            let is_root = matches!(
                lower.as_str(),
                ":root" | "html" | "body" | "window" | ".app" | ".workspace"
            );
            let is_primary = matches!(
                lower.as_str(),
                ".primary" | ".button-primary" | ".button.primary" | "button.primary"
            );
            let field = selector_field(&lower);
            if !is_root && !is_primary && field.is_none() {
                if warnings.len() < 25 {
                    warnings.push(format!("Unsupported selector `{selector}` skipped"));
                }
                continue;
            }
            for (prop, raw_val) in split_declarations(body) {
                if prop.starts_with("--") {
                    continue;
                }
                let prop_lower = prop.to_ascii_lowercase();
                let value = match expand_vars(&raw_val, &vars, 0) {
                    Ok(v) => v,
                    Err(e) => {
                        if warnings.len() < 25 {
                            warnings.push(format!("{prop}: {e}"));
                        }
                        continue;
                    }
                };
                let res: Result<(), String> = if is_root {
                    match prop_lower.as_str() {
                        "background" | "background-color" => {
                            parse_color(&value).map(|c| out.bg = Some(c))
                        }
                        "color" => parse_color(&value).map(|c| out.text = Some(c)),
                        "border-radius" | "radius" => {
                            parse_px(&value).map(|px| out.radius = Some(px.clamp(0., 24.)))
                        }
                        "font-family" => {
                            let fam = parse_font_family(&value);
                            if fam.is_empty() {
                                Err(format!("Empty font-family in `{selector}`"))
                            } else {
                                out.font_family = Some(fam);
                                Ok(())
                            }
                        }
                        "font-size" => {
                            parse_font_size_scale(&value).map(|s| out.font_scale = Some(s))
                        }
                        _ => {
                            if warnings.len() < 25 {
                                warnings.push(format!("Property `{prop}` on `{selector}` skipped"));
                            }
                            Ok(())
                        }
                    }
                } else if is_primary {
                    match prop_lower.as_str() {
                        "background" | "background-color" => {
                            parse_color(&value).map(|c| out.accent = Some(c))
                        }
                        "color" => parse_color(&value).map(|c| out.on_accent = Some(c)),
                        "border-color" => parse_color(&value).map(|c| out.accent = Some(c)),
                        _ => {
                            if warnings.len() < 25 {
                                warnings.push(format!("Property `{prop}` on `{selector}` skipped"));
                            }
                            Ok(())
                        }
                    }
                } else {
                    let Some(f) = field else {
                        return Err(format!("Unsupported selector `{selector}`"));
                    };
                    match prop_lower.as_str() {
                        "background" | "background-color" | "color" | "border-color" | "fill" => {
                            parse_color(&value).map(|c| set_color(&mut out, f, c))
                        }
                        "border-radius" | "radius" => {
                            parse_px(&value).map(|px| out.radius = Some(px.clamp(0., 24.)))
                        }
                        _ => {
                            if warnings.len() < 25 {
                                warnings.push(format!("Property `{prop}` on `{selector}` skipped"));
                            }
                            Ok(())
                        }
                    }
                };
                if let Err(e) = res
                    && warnings.len() < 25
                {
                    warnings.push(e);
                }
            }
        }
    }
    Ok((out, warnings))
}

pub fn expand_path(raw: &str) -> PathBuf {
    let s = raw.trim();
    if (s == "~" || s.starts_with("~/"))
        && let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
    {
        return if s == "~" { home } else { home.join(&s[2..]) };
    }
    PathBuf::from(s)
}

pub fn default_css_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))?;
    Some(base.join("subbake/theme.css"))
}

pub fn file_mtime(path: &str) -> Option<std::time::SystemTime> {
    if path.trim().is_empty() {
        return None;
    }
    std::fs::metadata(expand_path(path))
        .and_then(|m| m.modified())
        .ok()
}

pub fn load_combined(path: &str, inline: &str) -> (CssOverrides, Vec<String>) {
    let mut out = CssOverrides::default();
    let mut warnings = Vec::new();
    if !path.trim().is_empty() {
        let p = expand_path(path);
        match std::fs::read_to_string(&p) {
            Ok(src) => match parse_css(&src) {
                Ok((o, w)) => {
                    out.merge(&o);
                    warnings.extend(w);
                }
                Err(e) => warnings.push(format!("{}: {e}", p.display())),
            },
            Err(e) => warnings.push(format!("{}: {e}", p.display())),
        }
    }
    if !inline.trim().is_empty() {
        match parse_css(inline) {
            Ok((o, w)) => {
                out.merge(&o);
                warnings.extend(w);
            }
            Err(e) => warnings.push(format!("Inline CSS: {e}")),
        }
    }
    warnings.truncate(20);
    (out, warnings)
}

pub fn template_css() -> &'static str {
    r#"/* SubBake Studio custom theme stylesheet
 *
 * Applied after the built-in theme and material transparency.
 * Hex (#rrggbb), #rrggbbaa, rgb(), rgba(), hsl(), hsla() are supported.
 * Use rgba() with alpha on glass materials when you want translucent fills.
 * Save this file to apply automatically (checked once per second).
 */
:root {
  /* Palette variables: */
  /* --bg: #191513; */
  /* --panel: #211c19; */
  /* --raised: rgba(48, 39, 33, 0.7); */
  /* --text: #f5ebe0; */
  /* --muted: #bbab9c; */
  /* --accent: #e6a15c; */
  /* --on-accent: #281608; */
  /* --tint: #412c1d; */
  /* --line: #40342b; */
  /* --popover: #211c19; */
  /* --danger: #ff918a; */
  /* --warning: #f5cd73; */

  /* Shape, font and size variables: */
  /* --radius: 8px; */
  /* --surface-opacity: 88%; */
  /* --font-family: "Noto Sans"; */
  /* --subtitle-font-family: "Noto Sans CJK SC"; */
  /* --font-scale: 105%; */
  /* --subtitle-size: 17px; */

  /* Reference CSS variables in other values with var(--name): */
  /* --brand: #e6a15c; */
  /* --accent: var(--brand); */
}

/* Selector overrides (applied after :root variables): */
.primary {
  /* background: #e6a15c; */
  /* color: #281608; */
}
.panel {
  /* background-color: rgba(33, 28, 25, 0.8); */
}
.raised {
  /* border-color: rgba(230, 161, 92, 0.45); */
}

/* Supported selectors:
 * :root, body, window        (background, color, font-family, font-size, border-radius)
 * .primary / .button.primary (background -> accent, color -> primary button text)
 * .bg, .surface, .panel, .sidebar, .raised, .popover, .menu, .line, .border,
 * .text, .muted, .accent, .tint, .selected, .danger, .warning
 */
"#
}

#[test]
fn css_variables_and_selectors_cascade() {
    let src = r#"
        /* comment with } brace */
        :root {
            --brand: #ff8800;
            --radius: 9px;
            --bg: #101820;
        }
        body { background: rgba(10, 20, 30, 0.5); font-family: "Noto Sans", sans-serif; }
        .primary { background: var(--brand); color: #000000; }
        .muted { color: hsl(30, 50%, 50%); }
    "#;
    let (out, warnings) = parse_css(src).expect("valid test value");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        out.accent,
        Some(parse_color("#ff8800").expect("valid test value"))
    );
    assert_eq!(
        out.on_accent,
        Some(parse_color("#000").expect("valid test value"))
    );
    assert_eq!(out.radius, Some(9.));
    assert_eq!(out.font_family.as_deref(), Some("Noto Sans"));
    assert!((out.bg.expect("valid test value").a - 0.5).abs() < 0.01);
    assert!((out.muted.expect("valid test value").h - 30. / 360.).abs() < 0.01);
}

#[test]
fn css_error_recovery_and_structure_errors() {
    let src = ":root { --accent: #123456; bad: nonsense; } .unknown-x { background: red; } .panel { background: not-a-color; }";
    let (out, warnings) = parse_css(src).expect("valid test value");
    assert_eq!(
        out.accent,
        Some(parse_color("#123456").expect("valid test value"))
    );
    assert!(warnings.len() >= 2);
    assert!(parse_css(".panel { background: #fff;").is_err());
    assert!(parse_css("/* unclosed").is_err());
    let inline_first = CssOverrides {
        bg: None,
        ..Default::default()
    };
    let mut merged = CssOverrides {
        bg: Some(parse_color("#000").expect("valid test value")),
        ..Default::default()
    };
    merged.merge(&inline_first);
    assert!(merged.bg.is_some());
}

#[test]
fn template_parses_cleanly_without_side_effects() {
    let (out, warnings) = parse_css(template_css()).expect("valid test value");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(out, CssOverrides::default());
}

#[test]
fn css_color_forms_round_trip() {
    assert!(
        (parse_color("#abc").expect("valid test value").to_rgb().g - (0xbb as f32 / 255.)).abs()
            < 0.001
    );
    assert_eq!(
        parse_color("#11223380").expect("valid test value").a,
        0x80 as f32 / 255.
    );
    assert!(parse_color("rgba(255, 0, 0, 50%)").is_ok());
    assert!(parse_color("rgb(10 20 30 / 0.4)").is_ok());
    assert!(parse_color("hsl(120, 40%, 50%)").is_ok());
}
