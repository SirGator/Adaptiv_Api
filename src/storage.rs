//! Opt-in persistence for the last verified adapter of a local application.
//! A loaded record is only evidence. AdaptiveHost::adapt rechecks all effects.
use crate::{Adapter, adapter::Link};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const FORMAT: u16 = 2;
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    format: u16,
    application: String,
    revision: u64,
    links: Vec<Link>,
    #[serde(default)]
    read_only: Vec<String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate(links: &[Link], read_only: &[String]) -> io::Result<()> {
    let mut names = BTreeSet::new();
    if (links.is_empty() && read_only.is_empty())
        || read_only
            .iter()
            .any(|name| name.is_empty() || !names.insert(name))
        || links.iter().any(|link| {
            link.reader.is_empty()
                || link.writer.is_empty()
                || link.slope == 0
                || link.accepted_mask == 0
                || !names.insert(&link.reader)
                || !names.insert(&link.writer)
        })
    {
        return Err(invalid("invalid adapter links"));
    }
    Ok(())
}

/// Use a trusted local directory. A per-application file lock serializes
/// cooperating writers even when the checkpoint itself is replaced.
pub struct AdapterStore {
    path: PathBuf,
    application: String,
    lock: File,
    revision: Option<u64>,
    adapter: Adapter,
}

impl AdapterStore {
    /// Opens the last checkpoint or an empty store. Corrupt or foreign
    /// checkpoints cause an error and are never silently overwritten.
    pub fn open(directory: impl AsRef<Path>, application: &str) -> io::Result<Self> {
        if application.is_empty()
            || !application
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid application ID",
            ));
        }
        let directory = directory.as_ref();
        fs::create_dir_all(directory)?;
        let directory = directory.canonicalize()?;
        let path = directory.join(format!("{application}.adapter.json"));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join(format!("{application}.lock")))?;
        lock.try_lock()?;
        let mut store = Self {
            path,
            application: application.to_owned(),
            lock,
            revision: None,
            adapter: Adapter::default(),
        };
        let file = match fs::symlink_metadata(&store.path) {
            Ok(meta) if meta.is_file() => File::open(&store.path)?,
            Ok(_) => return Err(invalid("expected a regular adapter file")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(store),
            Err(e) => return Err(e),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid("adapter file too large"));
        }
        let checkpoint: Checkpoint = serde_json::from_slice(&bytes)?;
        // Format 1 had no discovered signatures. A legacy link still has
        // to pass current probes and cannot seed a discovered binding.
        let legacy = checkpoint.format == 1 && checkpoint.links.iter().all(|l| l.schema.is_none());
        if (!legacy && checkpoint.format != FORMAT) || checkpoint.application != application {
            return Err(invalid("unsupported adapter format or wrong application"));
        }
        validate(&checkpoint.links, &checkpoint.read_only)?;
        store.revision = Some(checkpoint.revision);
        store.adapter.links = checkpoint.links;
        store.adapter.read_only = checkpoint.read_only;
        Ok(store)
    }

    pub fn revision(&self) -> Option<u64> {
        self.revision
    }

    pub fn adapter(&self) -> &Adapter {
        &self.adapter
    }

    /// Save a verified candidate before publishing it. Failed writes leave the
    /// previous checkpoint and in-memory adapter intact.
    pub fn save(&mut self, revision: u64, adapter: &Adapter) -> io::Result<()> {
        validate(&adapter.links, &adapter.read_only)?;
        if self.revision == Some(revision) && self.adapter == *adapter {
            return Ok(());
        }
        let checkpoint = Checkpoint {
            format: FORMAT,
            application: self.application.clone(),
            revision,
            links: adapter.links.clone(),
            read_only: adapter.read_only.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&checkpoint)?;
        if bytes.len() > MAX_BYTES {
            return Err(invalid("adapter file too large"));
        }
        let directory = self
            .path
            .parent()
            .ok_or_else(|| invalid("missing adapter directory"))?;
        let mut file = NamedTempFile::new_in(directory)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|e| e.error)?;
        self.revision = Some(revision);
        self.adapter.links = checkpoint.links;
        self.adapter.read_only = checkpoint.read_only;
        Ok(())
    }
}

impl Drop for AdapterStore {
    fn drop(&mut self) {
        // During concurrent process creation another descriptor may still
        // refer to this open file until exec. Release the lock explicitly.
        let _ = self.lock.unlock();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn closing_a_store_releases_the_lock_even_with_a_duplicate_descriptor() {
        let dir = tempfile::tempdir().unwrap();
        let first = AdapterStore::open(dir.path(), "demo").unwrap();
        let duplicate = first.lock.try_clone().unwrap();
        assert!(AdapterStore::open(dir.path(), "demo").is_err());
        drop(first);
        let second = AdapterStore::open(dir.path(), "demo").unwrap();
        drop(duplicate);
        assert!(AdapterStore::open(dir.path(), "demo").is_err());
        drop(second);
    }
}
