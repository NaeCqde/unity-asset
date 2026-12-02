//! `unity`: inspect, dump and extract Unity asset bundles from the command line.
//!
//! Every subcommand takes `--json` and then prints exactly one JSON document on stdout
//! (nothing else); without it a compact human-readable form is printed. Diagnostics go
//! to stderr and any failure exits non-zero.

mod classes;
mod cli;
mod cmd;
mod output;
mod texture_formats;

use anyhow::Result;
use clap::Parser;
use cli::{Cli, Cmd};

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Info {
            bundles,
            json,
            strict,
        } => cmd::info::run(&bundles, json, strict),
        Cmd::Ls {
            bundle,
            class,
            limit,
            json,
        } => cmd::ls::run(&bundle, class.as_deref(), limit, json),
        Cmd::Tree {
            bundle,
            class,
            index,
            json,
        } => cmd::tree::run(&bundle, &class, index, json),
        Cmd::Peek {
            bundle,
            class,
            path_id,
            depth,
            json,
            strict,
        } => cmd::peek::run(&bundle, &class, path_id, depth, json, strict),
        Cmd::Formats { bundle, json: _ } => cmd::formats::run(&bundle),
        Cmd::Objects {
            bundle,
            out,
            class,
            max_bytes,
            max_array,
            json,
            strict,
        } => cmd::objects::run(&cmd::objects::Args {
            bundle,
            out,
            class,
            max_bytes,
            max_array,
            json,
            strict,
        }),
        Cmd::Extract {
            bundle,
            out,
            json,
            strict,
        } => cmd::extract::run(&bundle, &out, json, strict),
        Cmd::BundleWrite {
            input,
            output,
            compression,
            json,
        } => cmd::bundle_write::run(&input, &output, &compression, json),
        Cmd::BundleRoundtrip {
            input,
            compression,
            json,
        } => cmd::bundle_write::roundtrip(&input, &compression, json),
        Cmd::Retarget {
            input,
            output,
            to,
            force,
            json,
            report,
        } => cmd::retarget::run(cmd::retarget::Args {
            input: &input,
            output: &output,
            to: &to,
            force,
            json,
            report,
        }),
        Cmd::RetargetCheck { bundle, at, json } => cmd::retarget_check::run(&bundle, &at, json),
        Cmd::Scene { bundle, json } => cmd::scene::run(&bundle, json),
        Cmd::Textures { bundle, out, json } => cmd::textures::run(&bundle, &out, json),
        Cmd::Meshes {
            bundle,
            out,
            obj,
            json,
        } => cmd::meshes::run(&bundle, &out, obj, json),
        Cmd::Materials { bundle, json } => cmd::materials::run(&bundle, json),
        Cmd::Anims { bundle, json } => cmd::anims::run(&bundle, json),
        Cmd::Yaml {
            bundle,
            out,
            check,
            json,
        } => cmd::yaml::run(&cmd::yaml::Args {
            bundle,
            out,
            check,
            json,
        }),
        Cmd::YamlParse { file, json } => cmd::yaml_parse::run(&file, json),
        Cmd::Package {
            bundle,
            out,
            assets_dir,
            shader_map,
            script_map,
            json,
        } => cmd::package::run(&cmd::package::Args {
            bundle,
            out,
            assets_dir,
            shader_map,
            script_map,
            json,
        }),
        Cmd::PackageRead { file, json } => cmd::package::read(&file, json),
        Cmd::PackageUnpack { file, out } => cmd::package::unpack(&file, &out),
        Cmd::Avatar { bundle, json } => cmd::avatar::run(&bundle, json),
    }
}

fn main() {
    // `unity ... | head` closes stdout early; exit quietly instead of printing a panic.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.to_string();
        if msg.contains("Broken pipe") {
            std::process::exit(0);
        }
        default_hook(info);
    }));
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
