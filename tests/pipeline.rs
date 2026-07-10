use std::fs;
use std::path::Path;

use elf_ctu::compile_db;
use elf_ctu::link_map;
use elf_ctu::matcher;

#[test]
fn link_map_to_compile_database_pipeline_excludes_unused_member() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("compile_commands.json");
    fs::write(
        &database,
        format!(
            r#"[
              {{"directory":"{0}","file":"/src/main.c","output":"main.o","arguments":["cc","-c","/src/main.c","-o","main.o"]}},
              {{"directory":"{0}","file":"/src/used.c","output":"used.o","arguments":["cc","-c","/src/used.c","-o","used.o"]}},
              {{"directory":"{0}","file":"/src/unused.c","output":"unused.o","arguments":["cc","-c","/src/unused.c","-o","unused.o"]}}
            ]"#,
            directory.path().display()
        ),
    )
    .unwrap();
    let inputs = link_map::parse("libcore.a(used.o) main.o (demo_used)\n");
    let commands = compile_db::load(&database).unwrap();
    let (selected, unresolved) =
        matcher::match_inputs(&inputs, &commands, Path::new(directory.path()));
    let names: Vec<_> = selected
        .iter()
        .map(|source| source.command.source.file_name().unwrap().to_string_lossy())
        .collect();
    assert_eq!(names, ["used.c", "main.c"]);
    assert!(unresolved.is_empty());
}
