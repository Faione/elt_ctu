//! Generate and merge Clang CTU external-definition mappings.
//!
//! `clang-extdef-mapping` emits `USR -> source` entries. LLVM 15 requires every USR in the final
//! index to be unique; therefore conflicting providers are reported in `conflicts.json` rather
//! than resolved by input order. Linker-aware weak/strong resolution can be added above this layer.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::model::SelectedSource;

#[derive(Debug, Serialize)]
struct Conflict {
    lookup: String,
    first: String,
    second: String,
}

/// Run `clang-extdef-mapping` for selected sources and write one deterministic global index.
///
/// CMake mode passes a compilation-database directory. Make mode has no database, so the captured
/// semantic compiler arguments are replayed directly after `--`.
pub fn generate(
    tool: &Path,
    compile_db_dir: Option<&Path>,
    sources: &[SelectedSource],
    output: &Path,
) -> Result<()> {
    let mut definitions = BTreeMap::new();
    let mut conflicts = Vec::new();
    for selected in sources {
        let mut command = Command::new(tool);
        if let Some(directory) = compile_db_dir {
            command
                .arg("-p")
                .arg(directory)
                .arg(&selected.command.source);
        } else {
            command
                .arg(&selected.command.source)
                .arg("--")
                .args(semantic_arguments(selected));
        }
        let result = command
            .current_dir(&selected.command.directory)
            .output()
            .with_context(|| format!("failed to run {}", tool.display()))?;
        if !result.status.success() {
            bail!(
                "clang-extdef-mapping failed for {}:\n{}",
                selected.command.source.display(),
                String::from_utf8_lossy(&result.stderr)
            );
        }
        merge_output(
            &String::from_utf8(result.stdout).context("extdef output is not UTF-8")?,
            &mut definitions,
            &mut conflicts,
        )?;
    }
    if !conflicts.is_empty() {
        let conflict_path = output.with_file_name("conflicts.json");
        fs::write(&conflict_path, serde_json::to_vec_pretty(&conflicts)?)?;
        bail!("duplicate CTU USRs; see {}", conflict_path.display());
    }
    let text = definitions
        .into_iter()
        .map(|(lookup, path)| format!("{lookup} {path}\n"))
        .collect::<String>();
    fs::write(output, text).with_context(|| format!("failed to write {}", output.display()))
}

fn semantic_arguments(selected: &SelectedSource) -> Vec<String> {
    let arguments = &selected.command.arguments;
    let mut result = Vec::new();
    // clang-extdef-mapping parses source but does not emit an object. Remove driver-only output and
    // dependency-file flags while retaining target, macro, language, include, and warning options.
    let mut index = 1; // Skip the compiler executable stored at argv[0].
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "-o" || argument == "-MF" || argument == "-MT" || argument == "-MQ" {
            index += 2;
            continue;
        }
        if argument == "-c"
            || argument == "-MD"
            || argument == "-MMD"
            || is_selected_source(argument, selected)
        {
            index += 1;
            continue;
        }
        result.push(argument.clone());
        index += 1;
    }
    result
}

fn is_selected_source(argument: &str, selected: &SelectedSource) -> bool {
    let path = Path::new(argument);
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };
    if !["c", "cc", "cpp", "cxx", "m", "mm"].contains(&extension.to_ascii_lowercase().as_str()) {
        return false;
    }
    crate::path_util::absolute(path, &selected.command.directory) == selected.command.source
}

fn merge_output(
    text: &str,
    definitions: &mut BTreeMap<String, String>,
    conflicts: &mut Vec<Conflict>,
) -> Result<()> {
    for line in text.lines() {
        let (lookup, path) = line
            .split_once(' ')
            .with_context(|| format!("invalid extdef line: {line:?}"))?;
        if let Some(first) = definitions.get(lookup) {
            // LLVM 15 rejects duplicate lookup keys. Keeping the conflict explicit is safer than
            // pretending CTU can reproduce the linker's weak/strong selection rules.
            if first != path {
                conflicts.push(Conflict {
                    lookup: lookup.to_owned(),
                    first: first.clone(),
                    second: path.to_owned(),
                });
            }
        } else {
            definitions.insert(lookup.to_owned(), path.to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_unique_definitions_in_sorted_order() {
        let mut definitions = BTreeMap::new();
        let mut conflicts = Vec::new();
        merge_output(
            "8:c:@F@b /b.c\n8:c:@F@a /a.c\n",
            &mut definitions,
            &mut conflicts,
        )
        .unwrap();
        assert_eq!(definitions.keys().next().unwrap(), "8:c:@F@a");
        assert!(conflicts.is_empty());
    }

    #[test]
    fn detects_duplicate_usr_with_different_provider() {
        let mut definitions = BTreeMap::new();
        let mut conflicts = Vec::new();
        merge_output(
            "8:c:@F@a /a.c\n8:c:@F@a /other.c\n",
            &mut definitions,
            &mut conflicts,
        )
        .unwrap();
        assert_eq!(conflicts.len(), 1);
    }

    #[test]
    fn rejects_malformed_line() {
        assert!(
            merge_output("missing_separator\n", &mut BTreeMap::new(), &mut Vec::new()).is_err()
        );
    }

    #[test]
    fn removes_driver_only_arguments_for_captured_make_command() {
        let source = SelectedSource {
            command: crate::model::CompileCommand {
                directory: "/build".into(),
                source: "/src/a.c".into(),
                output: "/build/a.o".into(),
                arguments: vec![
                    "clang".into(),
                    "-I/include".into(),
                    "-MMD".into(),
                    "-MF".into(),
                    "a.d".into(),
                    "-c".into(),
                    "/src/a.c".into(),
                    "-o".into(),
                    "/build/a.o".into(),
                ],
            },
            link_input: crate::model::LinkInput::Object { path: "a.o".into() },
        };
        assert_eq!(semantic_arguments(&source), ["-I/include"]);
    }
}
