//! Serializable records shared by capture, matching, and bundle generation.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One input that the linker actually loaded into the final artifact.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkInput {
    /// An object passed to the linker directly.
    Object { path: PathBuf },
    /// A single member selected from a static archive.
    ArchiveMember { archive: PathBuf, member: PathBuf },
}

/// A reproducible translation-unit compilation.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CompileCommand {
    /// Working directory in which relative flags and paths are interpreted.
    pub directory: PathBuf,
    /// Main source file of the translation unit.
    pub source: PathBuf,
    /// Object emitted by this invocation.
    pub output: PathBuf,
    /// Compiler executable followed by its original arguments.
    pub arguments: Vec<String>,
}

/// A compile command proven to contribute to the final artifact.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SelectedSource {
    #[serde(flatten)]
    pub command: CompileCommand,
    pub link_input: LinkInput,
}

/// Metadata recorded around one real linker invocation.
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

/// Detailed result of joining link inputs with compilation provenance.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SourcesDocument {
    pub artifact: PathBuf,
    pub artifact_format: String,
    pub sources: Vec<SelectedSource>,
    pub unresolved_link_inputs: Vec<LinkInput>,
}

/// Small machine-readable summary printed by the `bundle` command.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub selected_source_count: usize,
    pub selected_sources: Vec<PathBuf>,
    pub unresolved_link_input_count: usize,
    pub extdef_status: String,
}
