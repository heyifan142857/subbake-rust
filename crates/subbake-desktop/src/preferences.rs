use gpui::WindowBackgroundAppearance as Background;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Material {
    #[default]
    Solid,
    Transparent,
    Frosted,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Corners {
    Square,
    #[default]
    Soft,
    Round,
}
impl Corners {
    pub fn radius(self) -> f32 {
        match self {
            Self::Square => 0.,
            Self::Soft => 6.,
            Self::Round => 14.,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub dark: bool,
    pub theme: String,
    pub system_theme: bool,
    pub corners: Corners,
    pub ui_radius: u8,
    pub motion: bool,
    pub pace: String,
    pub shell: Option<PathBuf>,
    pub material: Material,
    pub opacity: u8,
    pub css_path: String,
    pub custom_css: String,
    pub ui_font: String,
    pub font_scale: u16,
    pub subtitle_font: String,
    pub subtitle_size: u8,
    pub mono_font: String,
    pub row_size: String,
    pub page_width: String,
    pub terminal_font_family: String,
    pub terminal_font_size: i64,
    pub terminal_font_weight: i64,
    pub terminal_line_height_percent: i64,
    pub terminal_font_ligatures: bool,
    pub terminal_cursor_shape: String,
    pub terminal_cursor_blink: bool,
    pub terminal_palette: String,
    pub terminal_minimum_contrast: i64,
    pub terminal_scroll_multiplier_percent: i64,
    pub terminal_alternate_scroll: bool,
    pub terminal_shell_args: String,
    pub terminal_working_directory: String,
    pub terminal_working_directory_path: String,
    pub terminal_env: String,
    pub terminal_detect_venv: bool,
    pub terminal_scrollback_lines: i64,
    pub language: String,
    #[serde(skip)]
    pub recent: Vec<PathBuf>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            dark: true,
            theme: "bake".into(),
            system_theme: false,
            corners: Corners::Soft,
            ui_radius: 6,
            motion: true,
            pace: "base".into(),
            shell: None,
            material: Material::Solid,
            opacity: 86,
            css_path: String::new(),
            custom_css: String::new(),
            ui_font: "auto".into(),
            font_scale: 100,
            subtitle_font: "auto".into(),
            subtitle_size: 16,
            mono_font: "auto".into(),
            row_size: "regular".into(),
            page_width: "centered".into(),
            terminal_font_family: "auto".into(),
            terminal_font_size: 13,
            terminal_font_weight: 400,
            terminal_line_height_percent: 138,
            terminal_font_ligatures: false,
            terminal_cursor_shape: "bar".into(),
            terminal_cursor_blink: false,
            terminal_palette: "bake".into(),
            terminal_minimum_contrast: 0,
            terminal_scroll_multiplier_percent: 100,
            terminal_alternate_scroll: true,
            terminal_shell_args: String::new(),
            terminal_working_directory: "project_or_file".into(),
            terminal_working_directory_path: String::new(),
            terminal_env: String::new(),
            terminal_detect_venv: false,
            terminal_scrollback_lines: 3000,
            language: "en".into(),
            recent: vec![],
        }
    }
}
impl Preferences {
    pub fn reset_appearance(&mut self) {
        let defaults = Self::default();
        self.dark = defaults.dark;
        self.theme = defaults.theme;
        self.system_theme = defaults.system_theme;
        self.corners = defaults.corners;
        self.ui_radius = defaults.ui_radius;
        self.motion = defaults.motion;
        self.pace = defaults.pace;
        self.material = defaults.material;
        self.opacity = defaults.opacity;
        self.ui_font = defaults.ui_font;
        self.font_scale = defaults.font_scale;
        self.subtitle_font = defaults.subtitle_font;
        self.subtitle_size = defaults.subtitle_size;
        self.mono_font = defaults.mono_font;
        self.row_size = defaults.row_size;
        self.page_width = defaults.page_width;
    }
    pub fn normalize(&mut self) {
        self.ui_radius = self.ui_radius.min(14);
        self.font_scale = self.font_scale.clamp(80, 130);
        self.subtitle_size = self.subtitle_size.clamp(12, 24);
        self.terminal_font_size = self.terminal_font_size.clamp(8, 36);
        self.terminal_font_weight = self.terminal_font_weight.clamp(100, 900);
        self.terminal_line_height_percent = self.terminal_line_height_percent.clamp(105, 200);
        self.terminal_minimum_contrast = self.terminal_minimum_contrast.clamp(0, 90);
        self.terminal_scroll_multiplier_percent =
            self.terminal_scroll_multiplier_percent.clamp(20, 500);
        self.terminal_scrollback_lines = self.terminal_scrollback_lines.clamp(0, 100_000);
        for (value, allowed, fallback) in [
            (&mut self.pace, &["quick", "base", "slow"][..], "base"),
            (
                &mut self.row_size,
                &["compact", "regular", "spacious"][..],
                "regular",
            ),
            (&mut self.page_width, &["centered", "wide"][..], "centered"),
            (
                &mut self.terminal_cursor_shape,
                &["bar", "block", "underline", "hollow"][..],
                "bar",
            ),
            (&mut self.terminal_palette, &["bake", "xterm"][..], "bake"),
            (&mut self.language, &["en", "zh"][..], "en"),
            (
                &mut self.terminal_working_directory,
                &[
                    "project_or_file",
                    "project",
                    "current_file",
                    "home",
                    "custom",
                ][..],
                "project_or_file",
            ),
        ] {
            if !allowed.contains(&value.as_str()) {
                *value = fallback.to_owned();
            }
        }
        for value in [
            &mut self.ui_font,
            &mut self.subtitle_font,
            &mut self.mono_font,
            &mut self.terminal_font_family,
        ] {
            *value = value.trim().to_owned();
            if value.is_empty() {
                *value = "auto".into();
            }
        }
    }
    pub fn is_dark(&self, window: &gpui::Window) -> bool {
        if self.system_theme {
            matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            )
        } else {
            self.dark
        }
    }
    pub fn background(&self) -> Background {
        match self.material {
            Material::Solid if self.corners == Corners::Square => Background::Opaque,
            Material::Solid => Background::Transparent,
            Material::Transparent => Background::Transparent,
            Material::Frosted if crate::backdrop::window_blur_supported() => Background::Blurred,
            Material::Frosted => Background::Transparent,
        }
    }
    pub fn blur_fallback(&self) -> bool {
        self.material == Material::Frosted && !crate::backdrop::window_blur_supported()
    }
    pub fn pace_factor(&self) -> f32 {
        match self.pace.as_str() {
            "quick" => 0.6,
            "slow" => 1.6,
            _ => 1.0,
        }
    }
    pub fn ui_font_family(&self) -> Option<&str> {
        (self.ui_font != "auto" && !self.ui_font.is_empty()).then_some(self.ui_font.as_str())
    }
    pub fn subtitle_font_family(&self) -> Option<&str> {
        (self.subtitle_font != "auto" && !self.subtitle_font.is_empty())
            .then_some(self.subtitle_font.as_str())
    }
    pub fn mono_font_family(&self) -> Option<&str> {
        (self.mono_font != "auto" && !self.mono_font.is_empty()).then_some(self.mono_font.as_str())
    }
    pub fn page_max_width(&self) -> f32 {
        if self.page_width == "wide" {
            960.
        } else {
            720.
        }
    }
    fn path() -> io::Result<PathBuf> {
        let home = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No state directory"))?;
        Ok(home.join("subbake/recent.json"))
    }
    pub fn load() -> Self {
        let mut p: Self = subbake_app::configuration::desktop_settings()
            .ok()
            .flatten()
            .unwrap_or_default();
        p.normalize();
        p.recent = Self::path()
            .ok()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        p.recent.retain(|path| path.is_absolute());
        p.recent.truncate(8);
        p
    }
    pub fn remember(&mut self, path: &Path) {
        if let Ok(path) = std::path::absolute(path) {
            self.recent.retain(|p| *p != path);
            self.recent.insert(0, path);
            self.recent.truncate(8);
        }
    }
    pub fn save(&self) -> io::Result<()> {
        subbake_app::configuration::save_desktop(self)
            .map_err(|_| io::Error::other("Cannot save desktop preferences"))
    }
    pub fn save_recent(&self) -> io::Result<()> {
        let path = Self::path()?;
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(file.as_file_mut(), &self.recent)?;
        file.persist(path)?;
        Ok(())
    }
}
#[test]
fn recent_is_bounded_and_unique() {
    let mut p = Preferences::default();
    for i in 0..10 {
        p.remember(Path::new(&format!("/show/{i}")));
    }
    p.remember(Path::new("/show/4"));
    assert_eq!(p.recent.len(), 8);
    assert_eq!(p.recent[0], Path::new("/show/4"));
    assert!(!p.recent[1..].contains(&p.recent[0]));
}

#[test]
fn window_corners_leave_controls_rounded() -> serde_json::Result<()> {
    let p: Preferences = serde_json::from_str(r#"{"corners":"Square"}"#)?;
    assert_eq!(p.corners, Corners::Square);
    assert_eq!(crate::theme::Theme::from_preferences(&p).radius, 6.);

    assert_eq!(p.background(), Background::Opaque);
    let saved: Preferences = serde_json::from_slice(&serde_json::to_vec(&p)?)?;

    assert_eq!(saved.corners, Corners::Square);
    Ok(())
}

#[test]
fn extended_preferences_round_trip_and_clamp() -> serde_json::Result<()> {
    let mut p: Preferences =
        serde_json::from_str(r#"{"opacity":50,"font_scale":160,"ui_font":"  "}"#)?;
    p.normalize();
    assert_eq!(p.font_scale, 130);
    assert_eq!(p.ui_font, "auto");
    p.ui_font = "Noto Sans".into();
    p.terminal_font_size = 15;
    p.pace = "quick".into();
    p.terminal_shell_args = "--login".into();
    let saved: Preferences = serde_json::from_slice(&serde_json::to_vec(&p)?)?;
    assert_eq!(saved.ui_font, "Noto Sans");
    assert_eq!(saved.terminal_font_size, 15);
    assert_eq!(saved.pace, "quick");
    assert_eq!(saved.terminal_shell_args, "--login");
    assert_eq!(Preferences::default().opacity, 86);
    Ok(())
}

#[test]
fn language_defaults_round_trips_and_normalizes() -> serde_json::Result<()> {
    let mut p: Preferences = serde_json::from_str("{}")?;
    assert_eq!(p.language, "en");
    p.language = "zh".into();
    p.normalize();
    let saved: Preferences = serde_json::from_slice(&serde_json::to_vec(&p)?)?;
    assert_eq!(saved.language, "zh");
    let mut other = p.clone();
    other.language = "fr".into();
    other.normalize();
    assert_eq!(other.language, "en");
    Ok(())
}
