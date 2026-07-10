//! Build-time capture for CMake and Make-style projects.
//!
//! CMake calls [`run_link_command`] through `C_LINKER_LAUNCHER`. Make calls
//! [`run_compiler_wrapper`] for every compiler-driver invocation. The wrapper uses `-c` to
//! distinguish compilation from linking, executes the original command first, and records facts
//! only after a successful compile.

use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use anyhow::{Context, Result, bail};

use crate::model::{CompileCommand, LinkProvenance};
use crate::path_util::{absolute, appended, output_argument};

/// Run a real compiler-driver link, request a linker map, and record provenance next to the output.
pub fn run_link_command(command: &[String]) -> Result<()> {
    if command.is_empty() {
        bail!("link command is empty");
    }
    let cwd = env::current_dir().context("cannot determine current directory")?;
    let output = output_argument(command, &cwd).context("link command has no -o output")?;
    let map_path = appended(&output, ".link.map");
    let (executed, linker_kind) = inject_map_option(command, &map_path);
    let status = execute(&executed)?;
    let provenance = LinkProvenance {
        schema_version: 1,
        artifact: output.clone(),
        artifact_format: artifact_format().to_owned(),
        cwd,
        linker_kind,
        original_command: command.to_vec(),
        executed_command: executed,
        link_map: map_path.exists().then_some(map_path),
        returncode: status.code().unwrap_or(1),
    };
    write_json(&appended(&output, ".link-provenance.json"), &provenance)?;
    exit_or_ok(status)
}

/// Wrap a Make compiler invocation, capturing compile records or delegating links to the launcher.
pub fn run_compiler_wrapper(
    real_compiler: &Path,
    capture_root: &Path,
    arguments: &[String],
) -> Result<()> {
    let mut command = vec![real_compiler.to_string_lossy().into_owned()];
    command.extend_from_slice(arguments);
    if is_compile(arguments) {
        run_compile_command(&command, capture_root)
    } else {
        run_link_command(&command)
    }
}

fn run_compile_command(command: &[String], capture_root: &Path) -> Result<()> {
    let cwd = env::current_dir().context("cannot determine current directory")?;
    let status = execute(command)?;
    if !status.success() {
        return exit_or_ok(status);
    }
    let arguments = command.to_vec();
    let output = output_argument(&arguments, &cwd).context("compile command has no -o output")?;
    let source = find_source(&arguments, &cwd).context("compile command has no C/C++ source")?;
    let record = CompileCommand {
        directory: cwd,
        source,
        output: output.clone(),
        arguments,
    };
    // The output path uniquely identifies a compile action in normal Make builds. Hashing it keeps
    // capture paths short, works for absolute object paths, and avoids races between parallel jobs.
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    output.hash(&mut hasher);
    let record_path = capture_root
        .join(format!("{:016x}", hasher.finish()))
        .join("compile-provenance.json");
    write_json(&record_path, &record)
}

fn execute(command: &[String]) -> Result<ExitStatus> {
    let (program, arguments) = command.split_first().context("empty command")?;
    Command::new(program)
        .args(arguments)
        .status()
        .with_context(|| format!("failed to execute {program}"))
}

fn exit_or_ok(status: ExitStatus) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        std::process::exit(status.code().unwrap_or(1));
    }
}

/// Add the platform link-map flags without changing the original argument order.
pub fn inject_map_option(command: &[String], map_path: &Path) -> (Vec<String>, String) {
    let mut executed = command.to_vec();
    if cfg!(target_os = "macos") {
        executed.push(format!("-Wl,-map,{}", map_path.display()));
        (executed, "apple-ld".to_owned())
    } else if cfg!(target_os = "linux") {
        executed.push(format!("-Wl,-Map,{}", map_path.display()));
        executed.push("-Wl,--cref".to_owned());
        (executed, "elf-gnu-or-lld".to_owned())
    } else {
        (executed, "unsupported".to_owned())
    }
}

fn artifact_format() -> &'static str {
    if cfg!(target_os = "macos") {
        "Mach-O"
    } else if cfg!(target_os = "linux") {
        "ELF"
    } else {
        "unknown"
    }
}

fn is_compile(arguments: &[String]) -> bool {
    arguments.iter().any(|argument| argument == "-c")
}

fn find_source(arguments: &[String], cwd: &Path) -> Option<PathBuf> {
    arguments.iter().rev().find_map(|argument| {
        let lower = argument.to_ascii_lowercase();
        [".c", ".cc", ".cpp", ".cxx", ".m", ".mm"]
            .iter()
            .any(|suffix| lower.ends_with(suffix))
            .then(|| absolute(argument, cwd))
    })
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    // Publish with rename so a concurrent bundle scan never observes a partially written record.
    let temporary = appended(path, ".tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(value)?)
        .with_context(|| format!("failed to write {}", temporary.display()))?;
    fs::rename(&temporary, path).with_context(|| format!("failed to publish {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_compile_but_not_link_commands() {
        assert!(is_compile(&[
            "-c".into(),
            "a.c".into(),
            "-o".into(),
            "a.o".into()
        ]));
        assert!(!is_compile(&["a.o".into(), "-o".into(), "app".into()]));
    }

    #[test]
    fn finds_c_and_cpp_sources() {
        assert_eq!(
            find_source(&["-c".into(), "src/a.cpp".into()], Path::new("/work")),
            Some(PathBuf::from("/work/src/a.cpp"))
        );
    }

    #[test]
    fn injects_platform_link_map_option() {
        let (command, kind) = inject_map_option(&["cc".into()], Path::new("/tmp/app.map"));
        if cfg!(target_os = "linux") || cfg!(target_os = "macos") {
            assert!(command.len() > 1);
            assert_ne!(kind, "unsupported");
        }
    }
}
