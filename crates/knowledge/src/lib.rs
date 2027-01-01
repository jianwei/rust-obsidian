mod library;
mod metadata;
mod query;
mod search;

pub use library::{LibraryIndex, LinkResolution, NoteMeta};
pub use metadata::{HeadingEntry, NoteAnalysis, analyze, collect_headings};
pub use query::{
    Pattern, PropertyTerm, Query, QueryError, QueryExpr, QueryTerm, TermScope, parse_query,
};
pub use search::{SearchHit, search_vault, search_vault_with_query};
