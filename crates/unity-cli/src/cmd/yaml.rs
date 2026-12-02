//! `unity yaml`: write every object of a bundle as a Unity YAML document.

use super::{all_objects, par_map};
use crate::output::{human_size, print_json};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use unity_io::{Bundle, ObjectEntry, SerializedFile};
use unity_yaml_bridge::{identical, object_document, read_asset_like, write_asset};

/// Arguments of `unity yaml`.
pub struct Args {
    /// The bundle.
    pub bundle: PathBuf,
    /// Output directory.
    pub out: PathBuf,
    /// Re-parse every written file and compare.
    pub check: bool,
    /// JSON summary instead of text.
    pub json: bool,
}

/// What happened to one object.
struct Record {
    entry: Value,
    failed: bool,
}

fn export(file: &SerializedFile, obj: &ObjectEntry, name: &str, out: &Path, check: bool) -> Record {
    let class = file.class_name(obj.class_id);
    let mut entry = json!({
        "class": class,
        "classId": obj.class_id,
        "fileId": obj.path_id,
        "file": name,
    });
    let result = (|| -> Result<(usize, Option<(bool, bool)>)> {
        let val = file.read_object(obj)?;
        let text = write_asset(&object_document(obj.class_id, obj.path_id, &val));
        let dest = out.join(name);
        std::fs::write(&dest, &text).with_context(|| format!("writing {}", dest.display()))?;
        if !check {
            return Ok((text.len(), None));
        }
        let back = std::fs::read_to_string(&dest)?;
        let docs = unity_yaml::parse(&back)?;
        let bytes_same = unity_yaml::to_string(&docs) == back && back == text;
        let vals_same = identical(&val, &read_asset_like(&back, &val)?);
        Ok((text.len(), Some((bytes_same, vals_same))))
    })();
    let mut failed = false;
    match result {
        Ok((size, checked)) => {
            entry["size"] = json!(size);
            if let Some((bytes_same, vals_same)) = checked {
                entry["byteIdentical"] = json!(bytes_same);
                entry["valIdentical"] = json!(vals_same);
                failed = !(bytes_same && vals_same);
            }
        }
        Err(e) => {
            entry["error"] = json!(format!("{e:#}"));
            failed = true;
        }
    }
    Record { entry, failed }
}

/// Run `unity yaml`.
pub fn run(args: &Args) -> Result<()> {
    let bundle = Bundle::open(&args.bundle)?;
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("creating {}", args.out.display()))?;
    let mut seen = HashSet::new();
    let jobs: Vec<_> = all_objects(&bundle)
        .map(|(f, o)| {
            let mut name = format!("{}_{}.asset", o.class_id, o.path_id);
            if !seen.insert(name.clone()) {
                // Two SerializedFiles may reuse a path id.
                name = format!("{}_{}_{}.asset", o.class_id, o.path_id, seen.len());
                seen.insert(name.clone());
            }
            (f, o, name)
        })
        .collect();
    let records = par_map(&jobs, |(f, o, name)| {
        export(f, o, name, &args.out, args.check)
    });
    let failures = records.iter().filter(|r| r.failed).count();
    let entries: Vec<Value> = records.into_iter().map(|r| r.entry).collect();
    let total: u64 = entries.iter().filter_map(|e| e["size"].as_u64()).sum();
    let summary = json!({
        "bundle": args.bundle.display().to_string(),
        "out": args.out.display().to_string(),
        "objects": entries.len(),
        "bytes": total,
        "checked": args.check,
        "failures": failures,
        "assets": entries,
    });
    std::fs::write(
        args.out.join("manifest.json"),
        serde_json::to_vec_pretty(&summary)?,
    )
    .context("writing manifest.json")?;
    if args.json {
        print_json(&summary)?;
    } else {
        println!(
            "wrote {} objects ({}) + manifest.json to {}",
            summary["objects"],
            human_size(total),
            args.out.display()
        );
        if args.check {
            let identical = summary["assets"].as_array().map_or(0, |a| {
                a.iter().filter(|e| e["byteIdentical"] == true).count()
            });
            println!("check: {identical}/{} byte-identical", summary["objects"]);
        }
        for e in summary["assets"].as_array().into_iter().flatten() {
            if let Some(err) = e["error"].as_str() {
                println!("error: {}: {err}", e["file"].as_str().unwrap_or(""));
            }
        }
    }
    if failures > 0 {
        bail!("{failures} object(s) failed to write or to round-trip");
    }
    Ok(())
}
