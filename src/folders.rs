use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;
use uuid::Uuid;

const MAX_FOLDERS: usize = 100;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Folder {
    pub(crate) title: String,
    pub(crate) path: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    folders: Vec<Folder>,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub(crate) revision: Uuid,
    config: Config,
}

impl Snapshot {
    pub(crate) fn folders(&self) -> &[Folder] {
        &self.config.folders
    }

    fn check_revision(&self, revision: Uuid) -> Result<(), FolderError> {
        if self.revision != revision {
            return Err(FolderError::Stale);
        }
        Ok(())
    }
}

pub(crate) enum Change {
    Add(Folder),
    Edit(usize, Folder),
    Remove(usize),
}

#[derive(Debug, Error)]
pub(crate) enum FolderError {
    #[error("The folder list changed. Review the current list and try again.")]
    Stale,
    #[error("Choose a folder from the list.")]
    Missing,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("File Drop could not write to disk. Check the directory and its permissions.")]
    Disk(#[source] anyhow::Error),
}

pub(crate) struct Folders {
    roots: Vec<PathBuf>,
    config_path: PathBuf,
    state: Mutex<Snapshot>,
}

impl Folders {
    pub(crate) fn open() -> Result<Self> {
        let current_dir = env::current_dir()?;
        let root = match env::var_os("FILE_DROP_ROOT") {
            Some(root) => current_dir.join(root),
            None => {
                let root = current_dir.join("inbox");
                fs::create_dir_all(&root).context("could not create inbox directory")?;
                root
            }
        };
        let config_path = env::var_os("FILE_DROP_CONFIG")
            .map(|path| current_dir.join(path))
            .unwrap_or_else(|| current_dir.join("state/config.json"));
        let extra_roots: Vec<PathBuf> = match env::var("FILE_DROP_EXTRA_ROOTS") {
            Ok(value) => serde_json::from_str(&value)
                .context("FILE_DROP_EXTRA_ROOTS must be a JSON array of absolute paths")?,
            Err(env::VarError::NotPresent) => Vec::new(),
            Err(error) => return Err(error).context("could not read FILE_DROP_EXTRA_ROOTS"),
        };
        Self::load(&root, &extra_roots, config_path)
    }

    fn load(root: &Path, extra_roots: &[PathBuf], config_path: PathBuf) -> Result<Self> {
        let root = canonical_root(root)?;
        let mut roots = vec![root.clone()];
        for path in extra_roots {
            let path = canonical_root(path)?;
            if !roots.contains(&path) {
                roots.push(path);
            }
        }
        let config = match File::open(&config_path) {
            Ok(file) => serde_json::from_reader(file)
                .with_context(|| format!("invalid JSON in {}", config_path.display()))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let config = Config {
                    folders: vec![Folder {
                        title: "Inbox".to_owned(),
                        path: root
                            .to_str()
                            .context("upload root must be UTF-8")?
                            .to_owned(),
                    }],
                };
                fs::create_dir_all(parent(&config_path))?;
                write_config(&config_path, &config)?;
                config
            }
            Err(error) => {
                return Err(error).with_context(|| format!("read {}", config_path.display()));
            }
        };
        ensure!(
            config.folders.len() <= MAX_FOLDERS,
            "too many folders in config"
        );
        for folder in &config.folders {
            validate_folder(folder)
                .with_context(|| format!("invalid folder in {}", config_path.display()))?;
        }

        Ok(Self {
            roots,
            config_path,
            state: Mutex::new(Snapshot {
                revision: Uuid::new_v4(),
                config,
            }),
        })
    }

    pub(crate) fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        self.state().clone()
    }

    pub(crate) fn change(&self, revision: Uuid, change: Change) -> Result<(), FolderError> {
        if let Change::Add(folder) | Change::Edit(_, folder) = &change {
            validate_folder(folder)?;
            self.directory(folder)?;
        }
        let mut state = self.state();
        state.check_revision(revision)?;
        let mut config = state.config.clone();
        match change {
            Change::Add(folder) => {
                if config.folders.len() >= MAX_FOLDERS {
                    return Err(FolderError::Invalid("You can save up to 100 folders."));
                }
                config.folders.push(folder);
            }
            Change::Edit(index, folder) => {
                *config.folders.get_mut(index).ok_or(FolderError::Missing)? = folder;
            }
            Change::Remove(index) => {
                if index >= config.folders.len() {
                    return Err(FolderError::Missing);
                }
                config.folders.remove(index);
            }
        }
        write_config(&self.config_path, &config).map_err(FolderError::Disk)?;
        *state = Snapshot {
            revision: Uuid::new_v4(),
            config,
        };
        Ok(())
    }

    pub(crate) fn save_upload(
        &self,
        revision: Uuid,
        index: usize,
        source: &Path,
        name: &str,
    ) -> Result<Folder, FolderError> {
        let folder = {
            let state = self.state();
            state.check_revision(revision)?;
            state
                .folders()
                .get(index)
                .cloned()
                .ok_or(FolderError::Missing)?
        };
        let directory = self.directory(&folder)?;
        let save = || -> Result<()> {
            let mut temporary = tempfile::Builder::new()
                .prefix(".file-drop-")
                .tempfile_in(&directory)?;
            io::copy(&mut File::open(source)?, temporary.as_file_mut())?;
            temporary.as_file().sync_all()?;
            temporary.persist_noclobber(directory.join(name))?;
            Ok(())
        };
        save().map_err(FolderError::Disk)?;
        Ok(folder)
    }

    fn directory(&self, folder: &Folder) -> Result<PathBuf, FolderError> {
        let directory = Path::new(&folder.path).canonicalize().map_err(|_| {
            FolderError::Invalid("File Drop can't see that folder. Check the path and the allowed locations in Settings.")
        })?;
        if !self.roots.iter().any(|root| directory.starts_with(root)) {
            return Err(FolderError::Invalid(
                "Choose a directory inside one of the allowed locations in Settings.",
            ));
        }
        if !directory.is_dir() {
            return Err(FolderError::Invalid(
                "The server path must point to a directory.",
            ));
        }
        Ok(directory)
    }

    fn state(&self) -> MutexGuard<'_, Snapshot> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

fn canonical_root(path: &Path) -> Result<PathBuf> {
    ensure!(
        path.is_absolute(),
        "upload root must be an absolute path: {}",
        path.display()
    );
    let root = path
        .canonicalize()
        .with_context(|| format!("could not open upload root {}", path.display()))?;
    ensure!(
        root.is_dir(),
        "upload root is not a directory: {}",
        path.display()
    );
    Ok(root)
}

fn validate_folder(folder: &Folder) -> Result<(), FolderError> {
    if folder.title.trim().is_empty() || folder.title.chars().count() > 100 {
        return Err(FolderError::Invalid(
            "Enter a folder title of 1–100 characters.",
        ));
    }
    if !Path::new(&folder.path).is_absolute()
        || folder.path.len() > 4096
        || folder.path.contains('\0')
    {
        return Err(FolderError::Invalid(
            "Enter a full server path starting with /.",
        ));
    }
    Ok(())
}

fn write_config(path: &Path, config: &Config) -> Result<()> {
    let mut temporary = NamedTempFile::new_in(parent(path))?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), config)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .with_context(|| format!("save {}", path.display()))?;
    Ok(())
}

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_destination_cannot_redirect_an_upload_after_removal() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("inbox");
        let receipts = root.join("receipts");
        let config_path = temp.path().join("config.json");
        fs::create_dir_all(&receipts)?;
        let folders = Folders::load(&root, &[], config_path.clone())?;
        folders.change(
            folders.snapshot().revision,
            Change::Add(Folder {
                title: "Receipts".into(),
                path: receipts.to_string_lossy().into_owned(),
            }),
        )?;
        let before_removal = folders.snapshot().revision;
        folders.change(before_removal, Change::Remove(0))?;
        let source = temp.path().join("upload");
        fs::write(&source, b"photo")?;

        assert!(matches!(
            folders.save_upload(before_removal, 0, &source, "photo.jpg"),
            Err(FolderError::Stale)
        ));
        assert!(!receipts.join("photo.jpg").exists());
        let reloaded = Folders::load(&root, &[], config_path)?;
        reloaded.save_upload(reloaded.snapshot().revision, 0, &source, "photo.jpg")?;
        assert_eq!(fs::read(receipts.join("photo.jpg"))?, b"photo");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_destination_cannot_follow_a_symlink_outside_the_root() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("inbox");
        let directory = root.join("receipts");
        let outside = temp.path().join("outside");
        fs::create_dir_all(&directory)?;
        fs::create_dir(&outside)?;
        let folders = Folders::load(&root, &[], temp.path().join("config.json"))?;
        folders.change(
            folders.snapshot().revision,
            Change::Add(Folder {
                title: "Receipts".into(),
                path: directory.to_string_lossy().into_owned(),
            }),
        )?;
        fs::remove_dir(&directory)?;
        std::os::unix::fs::symlink(&outside, &directory)?;
        let source = temp.path().join("upload");
        fs::write(&source, b"photo")?;

        assert!(matches!(
            folders.save_upload(folders.snapshot().revision, 1, &source, "photo.jpg"),
            Err(FolderError::Invalid(_))
        ));
        assert!(!outside.join("photo.jpg").exists());
        Ok(())
    }

    #[test]
    fn an_existing_subfolder_of_an_extra_root_can_be_added_and_used() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let inbox = temp.path().join("inbox");
        let shared = temp.path().join("Shared");
        let receipts = shared.join("Bokföring/00 Inkorg");
        fs::create_dir(&inbox)?;
        fs::create_dir_all(&receipts)?;
        let folders = Folders::load(&inbox, &[shared], temp.path().join("config.json"))?;
        let snapshot = folders.snapshot();
        assert_eq!(
            snapshot.folders()[0].path,
            inbox.canonicalize()?.to_string_lossy()
        );
        folders.change(
            snapshot.revision,
            Change::Add(Folder {
                title: "Receipts".into(),
                path: receipts.to_string_lossy().into_owned(),
            }),
        )?;
        let source = temp.path().join("upload");
        fs::write(&source, b"photo")?;

        folders.save_upload(folders.snapshot().revision, 1, &source, "photo.jpg")?;

        assert_eq!(fs::read(receipts.join("photo.jpg"))?, b"photo");
        assert!(!inbox.join("photo.jpg").exists());
        Ok(())
    }
}
