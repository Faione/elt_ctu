//! Orchestrate link-map parsing, source matching, and LLVM CTU artifact generation.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::compile_db;
use crate::extdef;
use crate::link_map;
use crate::matcher;
use crate::model::{CompileCommand, LinkProvenance, Manifest, SelectedSource, SourcesDocument};
use crate::path_util::appended;

/// Inputs accepted by the `bundle` command.
#[derive(Debug)]
pub struct BundleOptions {
    pub artifact: PathBuf,
    pub compile_commands: Option<PathBuf>,
    pub capture_root: Option<PathBuf>,
    pub output: PathBuf,
    pub clang_extdef_mapping: Option<PathBuf>,
    pub skip_extdef: bool,
}

/// Build a CTU bundle for one captured executable or shared library.
pub fn build(options: BundleOptions) -> Result<()> {
    if options.compile_commands.is_none() && options.capture_root.is_none() {
        bail!("one of --compile-commands or --capture-root is required");
    }
    let artifact = absolutize(&options.artifact)?;
    let provenance_path = appended(&artifact, ".link-provenance.json");
    let provenance: LinkProvenance = read_json(&provenance_path)?;
    let map_path = provenance
        .link_map
        .as_ref()
        .context("link provenance has no link map")?;
    let map = fs::read_to_string(map_path)
        .with_context(|| format!("failed to read link map {}", map_path.display()))?;
    // The link map is the authority for participation. Build-system source lists are only a
    // candidate superset and would incorrectly include unused static-library members.
    let inputs = link_map::parse(&map);
    let commands = load_commands(&options)?;
    let (sources, unresolved) = matcher::match_inputs(&inputs, &commands, &provenance.cwd);

    fs::create_dir_all(&options.output)?;
    let document = SourcesDocument {
        artifact: artifact.clone(),
        artifact_format: provenance.artifact_format,
        sources: sources.clone(),
        unresolved_link_inputs: unresolved.clone(),
    };
    write_json(&options.output.join("sources.json"), &document)?;
    write_invocations(&options.output.join("invocations.yaml"), &sources)?;

    let extdef_status = if options.skip_extdef {
        "skipped".to_owned()
    } else {
        let tool = options
            .clang_extdef_mapping
            .or_else(|| find_on_path("clang-extdef-mapping"))
            .context(
                "clang-extdef-mapping not found; pass --skip-extdef for provenance-only mode",
            )?;
        let compile_db_dir = options.compile_commands.as_deref().and_then(Path::parent);
        extdef::generate(
            &tool,
            compile_db_dir,
            &sources,
            &options.output.join("externalDefMap.txt"),
        )?;
        "generated".to_owned()
    };
    let manifest = Manifest {
        selected_source_count: sources.len(),
        selected_sources: sources
            .iter()
            .map(|source| source.command.source.clone())
            .collect(),
        unresolved_link_input_count: unresolved.len(),
        extdef_status,
    };
    write_json(&options.output.join("manifest.json"), &manifest)?;
    println!("{}", serde_json::to_string_pretty(&manifest)?);
    Ok(())
}

fn load_commands(options: &BundleOptions) -> Result<Vec<CompileCommand>> {
    let mut commands = Vec::new();
    if let Some(path) = &options.compile_commands {
        commands.extend(compile_db::load(path)?);
    }
    if let Some(root) = &options.capture_root {
        commands.extend(compile_db::load_captured(root)?);
    }
    Ok(commands)
}

fn write_invocations(path: &Path, sources: &[SelectedSource]) -> Result<()> {
    let mut output = String::new();
    for source in sources {
        // JSON strings are valid YAML scalars and correctly escape spaces, quotes, and backslashes.
        output.push_str(&serde_json::to_string(
            &source.command.source.to_string_lossy(),
        )?);
        output.push_str(":\n");
        for argument in &source.command.arguments {
            output.push_str("  - ");
            output.push_str(&serde_json::to_string(argument)?);
            output.push('\n');
        }
    }
    fs::write(path, output).with_context(|| format!("failed to write {}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid JSON {}", path.display()))
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)
        .with_context(|| format!("failed to write {}", path.display()))
}

fn absolutize(path: &Path) -> Result<PathBuf> {
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()?.join(path)
    })
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|path| path.join(name))
            .find(|path| path.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CompileCommand, LinkInput};

    #[test]
    fn writes_llvm_invocation_yaml_shape() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("invocations.yaml");
        let source = SelectedSource {
            command: CompileCommand {
                directory: "/build".into(),
                source: "/src/a.c".into(),
                output: "/build/a.o".into(),
                arguments: vec!["clang".into(), "-c".into(), "/src/a.c".into()],
            },
            link_input: LinkInput::Object { path: "a.o".into() },
        };
        write_invocations(&path, &[source]).unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(text.starts_with("\"/src/a.c\":\n"));
        assert!(text.contains("  - \"clang\"\n"));
    }
}
