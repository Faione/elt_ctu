//! Command-line entry point. All build-system-independent behavior lives in the library modules.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use elf_ctu::{bundle, capture};

#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// CMake linker launcher: run the command after `--` and record its map.
    LinkLauncher {
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Make compiler wrapper: capture compile commands and link provenance.
    CompilerWrapper {
        #[arg(long)]
        real_compiler: PathBuf,
        #[arg(long)]
        capture_root: PathBuf,
        #[arg(last = true)]
        arguments: Vec<String>,
    },
    /// Generate sources.json, invocations.yaml, and externalDefMap.txt.
    Bundle {
        #[arg(long)]
        artifact: PathBuf,
        #[arg(long)]
        compile_commands: Option<PathBuf>,
        #[arg(long)]
        capture_root: Option<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[arg(long)]
        clang_extdef_mapping: Option<PathBuf>,
        #[arg(long)]
        skip_extdef: bool,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::LinkLauncher { command } => capture::run_link_command(&command),
        Command::CompilerWrapper {
            real_compiler,
            capture_root,
            arguments,
        } => capture::run_compiler_wrapper(&real_compiler, &capture_root, &arguments),
        Command::Bundle {
            artifact,
            compile_commands,
            capture_root,
            output,
            clang_extdef_mapping,
            skip_extdef,
        } => bundle::build(bundle::BundleOptions {
            artifact,
            compile_commands,
            capture_root,
            output,
            clang_extdef_mapping,
            skip_extdef,
        }),
    }
}
