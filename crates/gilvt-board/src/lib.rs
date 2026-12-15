//! The project board's storage: one global SQLite file, schema migration and project resolution.

mod db;
mod ops;
mod project;
mod query;
mod render;
mod timefmt;
mod types;

pub use db::{default_path, Access, Board, Opened};
pub use ops::{Applied, Op};
pub use project::{project_of, readme_name, resolve_project_dir};
pub use query::{task_status, CardDetail, CardView, EventView, LinkView, NoteUpdate, ProjectRef, ProjectView, Snapshot, TaskView};
pub use render::{applied_text, export_markdown, list_json, list_text, naming_hint, notes_update_text, onboarding_hint, show_text, summary, summary_with_seen, NOTES_UPDATE_MAX_CHARS};
pub use types::{BoardError, CardId, Kind, NameSource, ProjectId, SessionRef, Status};

#[cfg(test)]
mod db_tests;
#[cfg(test)]
mod project_tests;
#[cfg(test)]
mod ops_tests;
#[cfg(test)]
mod render_tests;
#[cfg(test)]
mod notes_tests;
