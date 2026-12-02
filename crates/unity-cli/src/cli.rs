//! The command line surface: one variant per subcommand, parsed by `clap`.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "unity",
    version,
    about = "Inspect, dump and extract Unity bundles and project text assets"
)]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Subcommand, Debug)]
pub enum Cmd {
    /// Nodes, SerializedFile count, Unity version and the class inventory of bundles.
    Info {
        /// One or more UnityFS bundles.
        #[arg(required = true)]
        bundles: Vec<PathBuf>,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
        /// Parse every object and fail on any parse error, trailing byte or layout issue.
        #[arg(long)]
        strict: bool,
    },
    /// List objects: file, path id, class and (when cheaply reachable) name.
    Ls {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Only this class (id or name, e.g. `28` or `Texture2D`).
        #[arg(long)]
        class: Option<String>,
        /// Stop after N objects.
        #[arg(long)]
        limit: Option<usize>,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Print the type tree of a class.
    Tree {
        /// The bundle.
        bundle: PathBuf,
        /// Class id or name.
        #[arg(long)]
        class: String,
        /// Which type-table entry of that class (MonoBehaviour has one per script).
        #[arg(long, default_value_t = 0)]
        index: usize,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Print the field tree of one object (the first of the class unless --path-id).
    Peek {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Class id or name.
        #[arg(long)]
        class: String,
        /// A specific object.
        #[arg(long)]
        path_id: Option<i64>,
        /// Levels of nesting to expand; deeper values are summarised.
        #[arg(long, default_value_t = 2)]
        depth: usize,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
        /// Fail when the type tree leaves trailing bytes.
        #[arg(long)]
        strict: bool,
    },
    /// Texture2D histogram over width, height, format and mip count (always JSON).
    Formats {
        /// The bundle.
        bundle: PathBuf,
        /// Accepted for symmetry; the output is always JSON.
        #[arg(long)]
        json: bool,
    },
    /// Write one `objects.json` per class under --out.
    Objects {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
        /// Only this class (id or name).
        #[arg(long)]
        class: Option<String>,
        /// Elide byte blobs longer than this.
        #[arg(long, default_value_t = 64)]
        max_bytes: usize,
        /// Elide arrays longer than this.
        #[arg(long, default_value_t = 4096)]
        max_array: usize,
        /// Print one JSON summary document.
        #[arg(long)]
        json: bool,
        /// Fail on trailing bytes or layout issues too (parse errors always fail).
        #[arg(long)]
        strict: bool,
    },
    /// Write every SerializedFile node and loose resource node plus a manifest.
    Extract {
        /// The bundle.
        bundle: PathBuf,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
        /// Print one JSON summary document.
        #[arg(long)]
        json: bool,
        /// Fail on any layout issue in the extracted SerializedFiles.
        #[arg(long)]
        strict: bool,
    },
    /// Repack a bundle (read, re-serialize, recompress) and print the node table and hashes.
    BundleWrite {
        /// The input bundle.
        input: PathBuf,
        /// The bundle to write.
        output: PathBuf,
        /// Block compression: none, lz4 or lzma.
        #[arg(long, default_value = "lz4")]
        compression: String,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Convert a bundle to another Unity version (2019.4 <-> 2022.3) and report what was lost.
    ///
    /// The input file is never modified: the result always goes to a new path, and an
    /// output that already exists is only overwritten with `--force`.
    Retarget {
        /// The source bundle (read only).
        input: PathBuf,
        /// The converted bundle to write.
        output: PathBuf,
        /// Target version: 2019.4 or 2022.3.
        #[arg(long)]
        to: String,
        /// Overwrite an existing output file.
        #[arg(long)]
        force: bool,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
        /// Also write the drop report as Markdown to this path.
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Report every object, serializedVersion and container header that does not match a
    /// Unity version, without converting (read only).
    RetargetCheck {
        /// The bundle to inspect.
        bundle: PathBuf,
        /// Version the bundle must match: 2019.4 or 2022.3.
        #[arg(long)]
        at: String,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Read, write and read again; report per-node and per-object equality (exit 1 on a difference).
    BundleRoundtrip {
        /// The bundle.
        input: PathBuf,
        /// Block compression of the rewritten bundle: none, lz4 or lzma.
        #[arg(long, default_value = "lz4")]
        compression: String,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Typed GameObject hierarchy: local TRS, world position, components, depth histogram.
    Scene {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Decode every Texture2D (streamed and Crunch included) to PNG plus a manifest.
    Textures {
        /// The bundle.
        bundle: PathBuf,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Write every mesh as neutral JSON (and optionally OBJ/MTL) plus a channel report.
    Meshes {
        /// The bundle.
        bundle: PathBuf,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
        /// Also write `.obj` / `.mtl` files.
        #[arg(long)]
        obj: bool,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Materials with shader, typed properties and resolved texture files.
    Materials {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// AnimationClips: bindings, classes and curve stores.
    Anims {
        /// The bundle.
        bundle: PathBuf,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Write every object as a Unity YAML document (`<ClassId>_<pathId>.asset`) plus a manifest.
    Yaml {
        /// The bundle or Unity project text asset (decided by extension).
        bundle: PathBuf,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
        /// Re-parse every written file and report byte-identical status.
        #[arg(long)]
        check: bool,
        /// Print one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Parse a Unity text asset (.asset/.prefab/.anim/...) and list or dump its documents.
    YamlParse {
        /// The YAML asset.
        file: PathBuf,
        /// Print one JSON document including every body.
        #[arg(long)]
        json: bool,
    },
}
