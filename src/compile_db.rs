//! Compilation provenance readers.
//!
//! CMake uses the standard `compile_commands.json` format. Make projects use small JSON records
//! emitted by the compiler wrapper. Both inputs normalize into [`CompileCommand`], so the rest of
//! the pipeline is independent of the original build system.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::model::CompileCommand;
use crate::path_util::{absolute, output_argument};

#[derive(Debug, Deserialize)]
struct RawCompileCommand {
    directory: PathBuf,
    file: PathBuf,
    output: Option<PathBuf>,
    command: Option<String>,
    arguments: Option<Vec<String>>,
}

/// Load a CMake/Clang compilation database.
pub fn load(path: &Path) -> Result<Vec<CompileCommand>> {
    let contents = fs::read_to_string(path)
        .with_context(|| format!("failed to read compilation database {}", path.display()))?;
    let entries: Vec<RawCompileCommand> = serde_json::from_str(&contents)
        .with_context(|| format!("invalid compilation database {}", path.display()))?;
    entries.into_iter().map(convert).collect()
}

fn convert(raw: RawCompileCommand) -> Result<CompileCommand> {
    let arguments = match (raw.arguments, raw.command) {
        (Some(arguments), _) => arguments,
        (None, Some(command)) => shlex::split(&command)
            .ok_or_else(|| anyhow::anyhow!("cannot parse compile command: {command}"))?,
        (None, None) => bail!("compile command has neither arguments nor command"),
    };
    let output = raw
        .output
        .map(|path| absolute(path, &raw.directory))
        .or_else(|| output_argument(&arguments, &raw.directory))
        .ok_or_else(|| anyhow::anyhow!("compile command for {:?} has no -o", raw.file))?;
    Ok(CompileCommand {
        source: absolute(raw.file, &raw.directory),
        output,
        directory: absolute(raw.directory, "/"),
        arguments,
    })
}

/// Recursively load compile records written by the Make compiler wrapper.
pub fn load_captured(root: &Path) -> Result<Vec<CompileCommand>> {
    let mut paths = Vec::new();
    visit(root, &mut |path| {
        if path.file_name().and_then(|name| name.to_str()) == Some("compile-provenance.json") {
            paths.push(path.to_path_buf());
        }
    })?;
    paths.sort();
    let commands: Vec<CompileCommand> = paths
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("failed to read {}", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("invalid compile provenance {}", path.display()))
        })
        .collect::<Result<_>>()?;
    // A rebuilt object may leave an older record in the capture tree. The object output is the
    // identity used by the linker, so keep one deterministic record per output path.
    Ok(commands
        .into_iter()
        .map(|command| (command.output.clone(), command))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect())
}

fn visit(root: &Path, callback: &mut impl FnMut(&Path)) -> Result<()> {
    if !root.exists() {
        bail!("capture root does not exist: {}", root.display());
    }
    if root.is_file() {
        callback(root);
        return Ok(());
    }
    for entry in fs::read_dir(root).with_context(|| format!("read_dir {}", root.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            visit(&path, callback)?;
        } else {
            callback(&path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_arguments_and_normalizes_relative_output() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("compile_commands.json");
        fs::write(
            &database,
            format!(
                r#"[{{"directory":"{}","file":"../src/a.c","output":"obj/a.o","arguments":["cc","-c","../src/a.c","-o","obj/a.o"]}}]"#,
                directory.path().display()
            ),
        )
        .unwrap();
        let commands = load(&database).unwrap();
        assert_eq!(commands[0].output, directory.path().join("obj/a.o"));
        assert!(commands[0].source.ends_with("src/a.c"));
    }

    #[test]
    fn loads_shell_command_form() {
        let directory = tempfile::tempdir().unwrap();
        let database = directory.path().join("compile_commands.json");
        fs::write(
            &database,
            format!(
                r#"[{{"directory":"{}","file":"a file.c","command":"cc -c 'a file.c' -o 'a file.o'"}}]"#,
                directory.path().display()
            ),
        )
        .unwrap();
        assert_eq!(load(&database).unwrap()[0].arguments[2], "a file.c");
    }
}
