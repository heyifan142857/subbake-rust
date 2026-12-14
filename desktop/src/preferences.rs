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
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub dark: bool,
    pub corners: Corners,
    pub motion: bool,
    pub shell: Option<PathBuf>,
    pub material: Material,
    pub opacity: u8,
    #[serde(skip)]
    pub recent: Vec<PathBuf>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            dark: true,
            corners: Corners::Soft,
            motion: true,
            shell: None,
            material: Material::Solid,
            opacity: 86,
            recent: vec![],
        }
    }
}
impl Preferences {
    pub fn background(&self) -> Background {
        match self.material {
            Material::Solid if self.corners == Corners::Square => Background::Opaque,
            Material::Solid => Background::Transparent,
            Material::Transparent => Background::Transparent,
            Material::Frosted => Background::Blurred,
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
        let mut p = subbake_app::configuration::desktop_settings::<Self>()
            .ok()
            .flatten()
            .unwrap_or_default();
        p.recent = Self::path()
            .ok()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        p.recent.retain(|path| path.is_absolute());
        p.recent.truncate(8);
        p.opacity = p.opacity.min(100);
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
