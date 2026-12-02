//! The `.unitypackage` container: a gzip-compressed tar whose top level holds one directory
//! per asset GUID with the files `asset`, `asset.meta`, `pathname` and optionally
//! `preview.png`. Folders have no `asset` file.

use crate::guid::Guid;
use crate::meta::Meta;
use crate::tar::{read_all, Kind, TarWriter};
use anyhow::{anyhow, bail, Context, Result};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

/// The mtime stamped on every entry unless [`Package::set_mtime`] says otherwise
/// (2024-01-01T00:00:00Z); fixed so repeated runs give identical archives.
pub const DEFAULT_MTIME: u64 = 1_704_067_200;

/// Upper bound for the decompressed size of an archive that is read.
const MAX_UNPACKED: u64 = 8 << 30;

/// Everything stored under one GUID directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetEntry {
    /// The `asset` file; `None` for folders.
    pub asset_bytes: Option<Vec<u8>>,
    /// The `asset.meta` file.
    pub meta: Meta,
    /// The `pathname` file: the project path, e.g. `Assets/Foo/bar.prefab`.
    pub pathname: String,
    /// The optional `preview.png`.
    pub preview: Option<Vec<u8>>,
}

/// A set of assets keyed by GUID. Iteration, and therefore the written archive, is ordered
/// by GUID.
#[derive(Clone, Debug)]
pub struct Package {
    entries: BTreeMap<Guid, AssetEntry>,
    skipped: Vec<String>,
    mtime: u64,
}

impl Default for Package {
    fn default() -> Self {
        Package::new()
    }
}

impl Package {
    /// An empty package.
    pub fn new() -> Package {
        Package {
            entries: BTreeMap::new(),
            skipped: Vec::new(),
            mtime: DEFAULT_MTIME,
        }
    }

    /// Set the mtime written to every tar entry (seconds since the epoch).
    pub fn set_mtime(&mut self, mtime: u64) {
        self.mtime = mtime;
    }

    /// Add an asset; fails when the GUID is already present or the meta names another GUID.
    pub fn add_asset(&mut self, guid: Guid, entry: AssetEntry) -> Result<()> {
        if self.entries.contains_key(&guid) {
            bail!("duplicate guid {guid}");
        }
        if let Some(g) = entry.meta.guid() {
            if g != guid {
                bail!("meta of {} names guid {g}, expected {guid}", entry.pathname);
            }
        }
        self.entries.insert(guid, entry);
        Ok(())
    }

    /// Add a folder (`folderAsset: yes` meta, no `asset` file).
    pub fn add_folder(&mut self, guid: Guid, pathname: &str) -> Result<()> {
        self.add_asset(
            guid,
            AssetEntry {
                asset_bytes: None,
                meta: Meta::folder(&guid),
                pathname: pathname.to_owned(),
                preview: None,
            },
        )
    }

    /// The entry of `guid`.
    pub fn get(&self, guid: &Guid) -> Option<&AssetEntry> {
        self.entries.get(guid)
    }

    /// All entries in GUID order.
    pub fn entries(&self) -> impl Iterator<Item = (&Guid, &AssetEntry)> {
        self.entries.iter()
    }

    /// Number of assets (folders included).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the package has no assets.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Archive entries that were read but are not part of any GUID directory
    /// (kept out of the package, listed here).
    pub fn skipped(&self) -> &[String] {
        &self.skipped
    }

    /// Serialize to a gzipped ustar archive. Per GUID: the directory entry, then `asset`,
    /// `asset.meta`, `pathname`, `preview.png`.
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut tar = TarWriter::new(self.mtime);
        for (guid, e) in &self.entries {
            tar.dir(guid.as_str())?;
            if let Some(a) = &e.asset_bytes {
                tar.file(&format!("{guid}/asset"), a)?;
            }
            tar.file(&format!("{guid}/asset.meta"), e.meta.text().as_bytes())?;
            tar.file(&format!("{guid}/pathname"), e.pathname.as_bytes())?;
            if let Some(p) = &e.preview {
                tar.file(&format!("{guid}/preview.png"), p)?;
            }
        }
        let mut gz = GzEncoder::new(Vec::new(), Compression::new(6));
        gz.write_all(&tar.finish())?;
        Ok(gz.finish()?)
    }

    /// Write the archive to `path`.
    pub fn write(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        std::fs::write(path, self.to_bytes()?)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// Parse a gzipped archive.
    pub fn from_bytes(bytes: &[u8]) -> Result<Package> {
        let mut raw = Vec::new();
        GzDecoder::new(bytes)
            .take(MAX_UNPACKED)
            .read_to_end(&mut raw)
            .context("decompressing the package")?;
        let mut p = Package::new();
        let mut parts: BTreeMap<Guid, Parts> = BTreeMap::new();
        for e in read_all(&raw)? {
            if e.kind == Kind::Dir {
                continue;
            }
            let Some((dir, file)) = e.name.split_once('/') else {
                p.skipped.push(e.name);
                continue;
            };
            let Ok(guid) = Guid::parse(dir) else {
                p.skipped.push(e.name);
                continue;
            };
            let slot = parts.entry(guid).or_default();
            match file {
                "asset" => slot.asset = Some(e.data),
                "asset.meta" => slot.meta = Some(e.data),
                "pathname" => slot.pathname = Some(e.data),
                "preview.png" => slot.preview = Some(e.data),
                _ => p.skipped.push(e.name),
            }
        }
        for (guid, part) in parts {
            p.entries.insert(guid, part.finish(&guid)?);
        }
        Ok(p)
    }

    /// Read a `.unitypackage` file.
    pub fn read(path: impl AsRef<Path>) -> Result<Package> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Package::from_bytes(&bytes).with_context(|| path.display().to_string())
    }

    /// Load an already extracted package directory (`<guid>/{asset,asset.meta,pathname,preview.png}`).
    /// Entries that are not GUID directories are skipped.
    pub fn from_dir(dir: impl AsRef<Path>) -> Result<Package> {
        let dir = dir.as_ref();
        let mut p = Package::new();
        for item in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            let Ok(guid) = Guid::parse(&name) else {
                p.skipped.push(name);
                continue;
            };
            if !item.file_type()?.is_dir() {
                p.skipped.push(name);
                continue;
            }
            let load = |file: &str| -> Result<Option<Vec<u8>>> {
                let path = item.path().join(file);
                match std::fs::read(&path) {
                    Ok(b) => Ok(Some(b)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(anyhow!("{}: {e}", path.display())),
                }
            };
            let part = Parts {
                asset: load("asset")?,
                meta: load("asset.meta")?,
                pathname: load("pathname")?,
                preview: load("preview.png")?,
            };
            p.entries.insert(guid, part.finish(&guid)?);
        }
        Ok(p)
    }

    /// Write the extracted layout `<dir>/<guid>/{asset,asset.meta,pathname,preview.png}`.
    pub fn unpack(&self, dir: impl AsRef<Path>) -> Result<()> {
        let dir = dir.as_ref();
        for (guid, e) in &self.entries {
            let d = dir.join(guid.as_str());
            std::fs::create_dir_all(&d)?;
            let put = |name: &str, data: &[u8]| {
                std::fs::write(d.join(name), data)
                    .with_context(|| format!("writing {}/{name}", d.display()))
            };
            if let Some(a) = &e.asset_bytes {
                put("asset", a)?;
            }
            put("asset.meta", e.meta.text().as_bytes())?;
            put("pathname", e.pathname.as_bytes())?;
            if let Some(pv) = &e.preview {
                put("preview.png", pv)?;
            }
        }
        Ok(())
    }

    /// Structural problems, one line each: meta guid differs from the directory, wrong
    /// `fileFormatVersion`, no importer, pathname outside `Assets/`, duplicate pathnames,
    /// a folder with an `asset` file or a file asset without one.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for (guid, e) in &self.entries {
            if e.meta.guid().as_ref() != Some(guid) {
                out.push(format!("{guid}: meta guid does not match the directory"));
            }
            if e.meta.file_format_version() != Some(2) {
                out.push(format!("{guid}: fileFormatVersion is not 2"));
            }
            if e.meta.importer().is_none() {
                out.push(format!("{guid}: meta has no importer block"));
            }
            if !e.pathname.starts_with("Assets/") {
                out.push(format!(
                    "{guid}: pathname {:?} does not start with Assets/",
                    e.pathname
                ));
            }
            if !seen.insert(e.pathname.as_str()) {
                out.push(format!("{guid}: duplicate pathname {:?}", e.pathname));
            }
            match (e.meta.is_folder(), &e.asset_bytes) {
                (true, Some(_)) => out.push(format!("{guid}: folder has an asset file")),
                (false, None) => out.push(format!("{guid}: asset file is missing")),
                _ => {}
            }
        }
        out
    }
}

#[derive(Default)]
struct Parts {
    asset: Option<Vec<u8>>,
    meta: Option<Vec<u8>>,
    pathname: Option<Vec<u8>>,
    preview: Option<Vec<u8>>,
}

impl Parts {
    fn finish(self, guid: &Guid) -> Result<AssetEntry> {
        let text = |b: Option<Vec<u8>>, what: &str| -> Result<String> {
            String::from_utf8(b.unwrap_or_default())
                .map_err(|_| anyhow!("{guid}/{what} is not UTF-8"))
        };
        let pathname = text(self.pathname, "pathname")?;
        // Unity's own writer may append a newline (older versions a `00` line); keep line one.
        let pathname = pathname.lines().next().unwrap_or("").to_owned();
        Ok(AssetEntry {
            asset_bytes: self.asset,
            meta: Meta::from_text(text(self.meta, "asset.meta")?),
            pathname,
            preview: self.preview,
        })
    }
}
