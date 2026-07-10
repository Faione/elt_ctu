use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkInput {
    Object { path: PathBuf },
    ArchiveMember { archive: PathBuf, member: PathBuf },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CompileCommand {
    pub directory: PathBuf,
    pub source: PathBuf,
    pub output: PathBuf,
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SelectedSource {
    #[serde(flatten)]
    pub command: CompileCommand,
    pub link_input: LinkInput,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LinkProvenance {
    pub schema_version: u32,
    pub artifact: PathBuf,
    pub artifact_format: String,
    pub cwd: PathBuf,
    pub linker_kind: String,
    pub original_command: Vec<String>,
    pub executed_command: Vec<String>,
    pub link_map: Option<PathBuf>,
    pub returncode: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourcesDocument {
    pub artifact: PathBuf,
    pub artifact_format: String,
    pub sources: Vec<SelectedSource>,
    pub unresolved_link_inputs: Vec<LinkInput>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub selected_source_count: usize,
    pub selected_sources: Vec<PathBuf>,
    pub unresolved_link_input_count: usize,
    pub extdef_status: String,
}
