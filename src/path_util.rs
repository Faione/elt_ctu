//! Small lexical path and compiler-output helpers.
//!
//! Paths are normalized without requiring them to exist. This matters during capture because an
//! output named by `-o` may not exist yet when its command line is inspected.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Resolve a path against `base` and remove lexical `.`/`..` components.
pub fn absolute(path: impl AsRef<Path>, base: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    if path.is_absolute() {
        normalize_lexically(path)
    } else {
        normalize_lexically(&base.as_ref().join(path))
    }
}

/// Append a suffix to a full file name instead of replacing its extension.
pub fn appended(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .unwrap_or_else(|| OsStr::new(""))
        .to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Find GCC/Clang's split (`-o file`) or joined (`-ofile`) output option.
pub fn output_argument(arguments: &[String], cwd: &Path) -> Option<PathBuf> {
    arguments.iter().enumerate().find_map(|(index, argument)| {
        if argument == "-o" {
            arguments.get(index + 1).map(|value| absolute(value, cwd))
        } else {
            argument
                .strip_prefix("-o")
                .filter(|value| !value.is_empty())
                .map(|value| absolute(value, cwd))
        }
    })
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                output.pop();
            }
            other => output.push(other.as_os_str()),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_split_and_joined_output_options() {
        let cwd = Path::new("/work");
        assert_eq!(
            output_argument(
                &["-c".into(), "a.c".into(), "-o".into(), "obj/a.o".into()],
                cwd
            ),
            Some(PathBuf::from("/work/obj/a.o"))
        );
        assert_eq!(
            output_argument(&["-c".into(), "a.c".into(), "-oobj/a.o".into()], cwd),
            Some(PathBuf::from("/work/obj/a.o"))
        );
    }

    #[test]
    fn appends_without_replacing_extension() {
        assert_eq!(
            appended(Path::new("/tmp/app.elf"), ".link.map"),
            PathBuf::from("/tmp/app.elf.link.map")
        );
    }
}
