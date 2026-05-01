use anyhow::{Context, Result};
use directories::ProjectDirs;
use std::path::{Path, PathBuf};

use super::model::Dataset;

#[derive(Debug, Clone)]
pub struct CacheDir {
    root: PathBuf,
}

impl CacheDir {
    pub fn discover() -> Result<Self> {
        let dirs = ProjectDirs::from("", "", "rgrid")
            .context("could not determine cache directory for this platform")?;
        let mut root = dirs.cache_dir().to_path_buf();
        if let Some(home) = std::env::var_os("HOME") {
            let preferred = PathBuf::from(home).join(".cache").join("rgrid");
            root = preferred;
        }
        std::fs::create_dir_all(&root)
            .with_context(|| format!("creating cache dir {}", root.display()))?;
        Ok(Self { root })
    }

    pub fn at(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)
            .with_context(|| format!("creating cache dir {}", root.display()))?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn dataset_path(&self) -> PathBuf {
        self.root.join("dataset.json")
    }

    pub fn raw_path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn save_dataset(&self, ds: &Dataset) -> Result<()> {
        let path = self.dataset_path();
        let f = std::fs::File::create(&path)
            .with_context(|| format!("opening {} for write", path.display()))?;
        serde_json::to_writer(f, ds).context("serializing dataset")?;
        Ok(())
    }

    pub fn load_dataset(&self) -> Result<Option<Dataset>> {
        let path = self.dataset_path();
        if !path.exists() {
            return Ok(None);
        }
        let f = std::fs::File::open(&path)
            .with_context(|| format!("opening {} for read", path.display()))?;
        let ds: Dataset = serde_json::from_reader(f).context("deserializing dataset")?;
        Ok(Some(ds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::{Dataset, DayMix};
    use chrono::NaiveDate;

    #[test]
    fn roundtrip_dataset() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = CacheDir::at(tmp.path()).unwrap();
        let mut ds = Dataset {
            source: "test".into(),
            fetched_at: chrono::Utc::now(),
            ..Dataset::default()
        };
        ds.series.insert(
            "DE".into(),
            vec![DayMix {
                date: NaiveDate::from_ymd_opt(2024, 6, 1).unwrap(),
                solar: 1.0,
                ..DayMix::default()
            }],
        );
        cache.save_dataset(&ds).unwrap();
        let loaded = cache.load_dataset().unwrap().unwrap();
        assert_eq!(loaded.source, "test");
        assert!((loaded.series["DE"][0].solar - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn load_missing_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = CacheDir::at(tmp.path()).unwrap();
        assert!(cache.load_dataset().unwrap().is_none());
    }
}
