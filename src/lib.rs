//! Link-aware source discovery and LLVM CTU bundle generation.
//!
//! The crate deliberately keeps two kinds of facts separate:
//!
//! - the linker map proves which objects and archive members entered the binary;
//! - compilation provenance explains which source and compiler arguments produced each object.
//!
//! Joining those facts avoids treating every source in a CMake target or static library as if it
//! participated in the final executable.

pub mod bundle;
pub mod capture;
pub mod compile_db;
pub mod extdef;
pub mod link_map;
pub mod matcher;
pub mod model;
pub mod path_util;
