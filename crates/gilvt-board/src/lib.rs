//! The project board's storage: one global SQLite file, schema migration and project resolution.

mod db;
mod project;
mod types;

pub use db::{default_path, Access, Board, Opened};
pub use project::resolve_project_dir;
pub use types::{BoardError, CardId, Kind, ProjectId, SessionRef, Status};

#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod project_tests;
