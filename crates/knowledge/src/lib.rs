mod library;
mod metadata;
mod search;

pub use library::{LibraryIndex, LinkResolution, NoteMeta};
pub use metadata::{HeadingEntry, NoteAnalysis, analyze, collect_headings};
pub use search::{SearchHit, search_vault};
