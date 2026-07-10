use std::collections::HashSet;
use std::path::PathBuf;

use regex::Regex;

use crate::model::LinkInput;

pub fn parse(text: &str) -> Vec<LinkInput> {
    let token = Regex::new(
        r"(?P<archive>[^\s\[\](),:]+\.a)(?:\[[^\]]+\])?\((?P<member>[^()]+\.o)\)|(?P<object>[^\s\[\](),:]+\.o)",
    )
    .expect("static link-map regex must compile");
    let apple_line = Regex::new(r"^\[\s*\d+\]\s+(.+)$").expect("static regex");
    let mut inputs = Vec::new();
    let mut seen = HashSet::new();
    let mut in_apple_objects = false;

    for raw in text.lines() {
        let line = raw.trim();
        if line == "# Object files:" {
            in_apple_objects = true;
            continue;
        }
        if in_apple_objects && line.starts_with("# Sections:") {
            in_apple_objects = false;
        }
        let candidate = if in_apple_objects {
            let Some(captures) = apple_line.captures(line) else {
                continue;
            };
            let value = captures.get(1).expect("capture exists").as_str();
            if value == "linker synthesized" {
                continue;
            }
            value
        } else {
            line
        };

        for captures in token.captures_iter(candidate) {
            let input = if let Some(archive) = captures.name("archive") {
                LinkInput::ArchiveMember {
                    archive: PathBuf::from(archive.as_str()),
                    member: PathBuf::from(
                        captures
                            .name("member")
                            .expect("archive member capture")
                            .as_str(),
                    ),
                }
            } else {
                LinkInput::Object {
                    path: PathBuf::from(captures.name("object").expect("object capture").as_str()),
                }
            };
            if seen.insert(input.clone()) {
                inputs.push(input);
            }
        }
    }
    inputs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gnu_archive_member_and_direct_object() {
        let map = "Archive member included to satisfy reference by file (symbol)\n\
                   /tmp/libcore.a(used.c.o) /tmp/main.c.o (demo_used)\n\
                   LOAD /tmp/main.c.o\n";
        assert_eq!(
            parse(map),
            vec![
                LinkInput::ArchiveMember {
                    archive: "/tmp/libcore.a".into(),
                    member: "used.c.o".into(),
                },
                LinkInput::Object {
                    path: "/tmp/main.c.o".into(),
                },
            ]
        );
    }

    #[test]
    fn parses_apple_archive_index_form() {
        let map = "# Object files:\n[ 0] linker synthesized\n[ 1] /tmp/main.c.o\n\
                   [ 2] /tmp/libcore.a[3](used.c.o)\n# Sections:\n";
        assert_eq!(
            parse(map),
            vec![
                LinkInput::Object {
                    path: "/tmp/main.c.o".into(),
                },
                LinkInput::ArchiveMember {
                    archive: "/tmp/libcore.a".into(),
                    member: "used.c.o".into(),
                },
            ]
        );
    }

    #[test]
    fn de_duplicates_repeated_map_mentions() {
        assert_eq!(parse("/tmp/a.o\nLOAD /tmp/a.o\n").len(), 1);
    }
}
