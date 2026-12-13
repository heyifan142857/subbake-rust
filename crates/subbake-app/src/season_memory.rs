//! Edit one season and language pair without replacing concurrent changes.
use crate::{
    AppError, AppResult,
    configuration::{ResolvedSettings, TranslationMode},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use subbake_core::storage::build_runtime_paths;
#[derive(Clone)]
pub struct SeasonMemory {
    root: PathBuf,
    path: PathBuf,
    baseline: Option<Vec<u8>>,
    pub entries: BTreeMap<String, String>,
}
fn invalid(msg: impl ToString) -> AppError {
    AppError::invalid_input(msg.to_string())
}
fn read(root: &Path, path: &Path) -> AppResult<Option<Vec<u8>>> {
    if root.join(".subbake").is_symlink()
        || path.is_symlink()
        || path.parent().is_none_or(Path::is_symlink)
    {
        return Err(invalid("Unsafe season memory path"));
    }
    Ok(if path.try_exists()? {
        Some(fs::read(path)?)
    } else {
        None
    })
}
impl SeasonMemory {
    pub fn open(
        root: PathBuf,
        season: u32,
        settings: &ResolvedSettings,
        tm: bool,
    ) -> AppResult<Self> {
        let dir = root.join(".subbake");
        let runtime = dir.join(format!("season-{season}"));
        let custom = dir.join("glossary").join(format!("season-{season}.json"));
        let tr = &settings.translation;
        let paths = build_runtime_paths(
            &root,
            &root,
            Some(&runtime),
            None,
            &tr.source_language,
            &tr.target_language,
            tr.mode == TranslationMode::Economy,
        );
        let path = if tm {
            paths.translation_memory_path
        } else if custom.exists() {
            custom
        } else {
            paths.glossary_path
        };
        let baseline = read(&root, &path)?;
        let entries = baseline
            .as_ref()
            .map(|b| serde_json::from_slice(b).map_err(invalid))
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            root,
            path,
            baseline,
            entries,
        })
    }
    pub fn save(mut self) -> AppResult<Self> {
        if self
            .entries
            .iter()
            .any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
        {
            return Err(invalid("Both fields are required"));
        }
        if read(&self.root, &self.path)? != self.baseline {
            return Err(invalid("Season memory changed. Reopen before saving."));
        }
        let data = serde_json::to_vec_pretty(&self.entries).map_err(invalid)?;
        fs::create_dir_all(
            self.path
                .parent()
                .ok_or_else(|| invalid("Missing parent"))?,
        )?;
        subbake_adapters::write_file_atomically(&self.path, &data)?;
        self.baseline = Some(data);
        Ok(self)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_or_linked_memory_cannot_overwrite() {
        let d = tempfile::tempdir().expect("dir");
        let open = || SeasonMemory::open(d.path().into(), 1, &ResolvedSettings::default(), false);
        let mut a = open().expect("new");
        let stale = a.clone();
        a.entries.insert("Alice".into(), "艾丽丝".into());
        let a = a.save().expect("save");
        assert!(stale.save().is_err());
        assert_eq!(a.entries, open().expect("reload").entries);
        fs::remove_file(&a.path).expect("remove");
        std::os::unix::fs::symlink("missing", &a.path).expect("link");
        assert!(open().is_err());
    }
}
