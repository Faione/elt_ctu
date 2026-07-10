//! Join linker-selected inputs with source-level compilation provenance.
//!
//! Direct objects are matched by normalized absolute output path. Archive maps commonly report
//! only a member basename, so that fallback is accepted only when exactly one compile command owns
//! the name. Ambiguity is returned to the caller instead of silently choosing the wrong source.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::model::{CompileCommand, LinkInput, SelectedSource};
use crate::path_util::absolute;

/// Return compile commands selected by the link and inputs that cannot be resolved safely.
pub fn match_inputs(
    inputs: &[LinkInput],
    commands: &[CompileCommand],
    link_cwd: &Path,
) -> (Vec<SelectedSource>, Vec<LinkInput>) {
    let by_output: HashMap<PathBuf, &CompileCommand> = commands
        .iter()
        .map(|command| (command.output.clone(), command))
        .collect();
    // Keep all basename owners: two targets can legitimately produce `util.o`, and guessing would
    // make the resulting CTU index unsound.
    let mut by_name: HashMap<PathBuf, Vec<&CompileCommand>> = HashMap::new();
    for command in commands {
        if let Some(name) = command.output.file_name() {
            by_name.entry(name.into()).or_default().push(command);
        }
    }

    let mut selected = Vec::new();
    let mut unresolved = Vec::new();
    let mut selected_sources = HashSet::new();
    for input in inputs {
        let command = match input {
            LinkInput::Object { path } => {
                let object = absolute(path, link_cwd);
                by_output
                    .get(&object)
                    .copied()
                    .or_else(|| unique_name(&by_name, &object))
            }
            LinkInput::ArchiveMember { member, .. } => unique_name(&by_name, member),
        };
        if let Some(command) = command {
            if selected_sources.insert(command.source.clone()) {
                selected.push(SelectedSource {
                    command: command.clone(),
                    link_input: input.clone(),
                });
            }
        } else {
            unresolved.push(input.clone());
        }
    }
    (selected, unresolved)
}

fn unique_name<'a>(
    by_name: &'a HashMap<PathBuf, Vec<&'a CompileCommand>>,
    path: &Path,
) -> Option<&'a CompileCommand> {
    let values = by_name.get(Path::new(path.file_name()?))?;
    (values.len() == 1).then_some(values[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(source: &str, output: &str) -> CompileCommand {
        CompileCommand {
            directory: "/build".into(),
            source: source.into(),
            output: output.into(),
            arguments: vec![],
        }
    }

    #[test]
    fn selects_archive_member_by_unique_object_name() {
        let commands = vec![
            command("/src/used.c", "/build/obj/used.c.o"),
            command("/src/unused.c", "/build/obj/unused.c.o"),
        ];
        let input = LinkInput::ArchiveMember {
            archive: "libcore.a".into(),
            member: "used.c.o".into(),
        };
        let (selected, unresolved) = match_inputs(&[input], &commands, Path::new("/build"));
        assert_eq!(selected[0].command.source, PathBuf::from("/src/used.c"));
        assert!(unresolved.is_empty());
    }

    #[test]
    fn rejects_ambiguous_archive_member_basename() {
        let commands = vec![
            command("/a/used.c", "/build/a/used.o"),
            command("/b/used.c", "/build/b/used.o"),
        ];
        let input = LinkInput::ArchiveMember {
            archive: "libcore.a".into(),
            member: "used.o".into(),
        };
        let (selected, unresolved) = match_inputs(&[input], &commands, Path::new("/build"));
        assert!(selected.is_empty());
        assert_eq!(unresolved.len(), 1);
    }
}
