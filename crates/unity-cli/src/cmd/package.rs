//! `unity package`, `unity package-read` and `unity package-unpack`: `.unitypackage` I/O.

use crate::output::{human_size, print_json};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use unity_export::{Options, RefMap};
use unity_io::Bundle;
use unity_package::Package;

/// Arguments of `unity package`.
pub struct Args {
    pub bundle: PathBuf,
    pub out: PathBuf,
    pub assets_dir: Option<PathBuf>,
    pub shader_map: Option<PathBuf>,
    pub script_map: Option<PathBuf>,
    pub json: bool,
}

/// Fixed file id of a `.shader` main object.
const SHADER_FILE_ID: i64 = 4_800_000;
/// Fixed file id of a `.cs` (MonoScript) main object.
const SCRIPT_FILE_ID: i64 = 11_500_000;

/// Export a bundle as a `.unitypackage`.
pub fn run(a: &Args) -> Result<()> {
    let bundle = Bundle::open(&a.bundle)?;
    let name = a
        .bundle
        .file_stem()
        .map_or_else(|| "bundle".to_owned(), |s| s.to_string_lossy().into_owned());
    let mut opts = Options::default();
    if let Some(p) = &a.shader_map {
        opts.shaders = RefMap::from_file(p, SHADER_FILE_ID)?;
    }
    if let Some(p) = &a.script_map {
        opts.scripts = RefMap::from_file(p, SCRIPT_FILE_ID)?;
    }
    let exported = unity_export::export(&bundle, &name, &opts)?;
    let bytes = exported.package.to_bytes()?;
    std::fs::write(&a.out, &bytes).with_context(|| format!("writing {}", a.out.display()))?;
    if let Some(dir) = &a.assets_dir {
        write_assets_dir(&exported.package, dir)?;
    }
    let report = &exported.report;
    if a.json {
        let mut doc = report.to_json();
        doc["archive"] = json!({"path": a.out.display().to_string(), "bytes": bytes.len(),
                                "entries": exported.package.len()});
        return print_json(&doc);
    }
    let (total, in_prefab, as_asset, rejected) = report.totals();
    println!(
        "wrote {} ({}), {} entries",
        a.out.display(),
        human_size(bytes.len() as u64),
        exported.package.len()
    );
    println!("objects {total}: {in_prefab} in prefabs, {as_asset} as assets, {rejected} rejected");
    for (class, c) in &report.classes {
        println!(
            "  {class:<22} total {:>5}  prefab {:>5}  asset {:>5}  rejected {:>5}",
            c.total, c.in_prefab, c.as_asset, c.rejected
        );
    }
    println!(
        "unresolved: {} missing shaders, {} unresolved scripts, {} dropped reference kinds",
        report.missing_shaders.len(),
        report.unresolved_scripts.len(),
        report.dropped_refs.len()
    );
    Ok(())
}

/// Write the project tree (`<dir>/Assets/...` with `.meta` files) of a package.
fn write_assets_dir(pkg: &Package, dir: &Path) -> Result<()> {
    for (_, e) in pkg.entries() {
        let target = dir.join(&e.pathname);
        let meta = dir.join(format!("{}.meta", e.pathname));
        match &e.asset_bytes {
            Some(b) => {
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&target, b)
                    .with_context(|| format!("writing {}", target.display()))?;
            }
            None => std::fs::create_dir_all(&target)?,
        }
        std::fs::write(&meta, e.meta.text())
            .with_context(|| format!("writing {}", meta.display()))?;
    }
    Ok(())
}

/// Describe the entries of a `.unitypackage`.
pub fn read(file: &Path, json: bool) -> Result<()> {
    let pkg = Package::read(file)?;
    let problems = pkg.problems();
    let entries: Vec<Value> = pkg
        .entries()
        .map(|(g, e)| {
            json!({"guid": g.as_str(), "pathname": e.pathname,
                   "importer": e.meta.importer().map(|i| format!("{i:?}")),
                   "bytes": e.asset_bytes.as_ref().map(Vec::len),
                   "preview": e.preview.as_ref().map(Vec::len)})
        })
        .collect();
    if json {
        return print_json(&json!({"entries": entries, "problems": problems,
                                  "skipped": pkg.skipped()}));
    }
    for e in &entries {
        println!(
            "{} {:>10}  {}",
            e["guid"].as_str().unwrap_or(""),
            e["bytes"]
                .as_u64()
                .map_or("folder".to_owned(), |b| b.to_string()),
            e["pathname"].as_str().unwrap_or("")
        );
    }
    println!("{} entries, {} problems", entries.len(), problems.len());
    for p in &problems {
        println!("  problem: {p}");
    }
    Ok(())
}

/// Extract a `.unitypackage` to `<out>/<guid>/...`.
pub fn unpack(file: &Path, out: &Path) -> Result<()> {
    let pkg = Package::read(file)?;
    pkg.unpack(out)?;
    println!("unpacked {} entries to {}", pkg.len(), out.display());
    Ok(())
}
