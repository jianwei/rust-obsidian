mod boundary;
mod files;
mod obsidian;
mod save;
mod scan;

pub use boundary::{
    AccessError, EXCLUDED_DIR_NAME, VaultRoot, is_excluded_path, resolve_single_file,
};
pub use files::FileError;
pub use obsidian::{
    ObsidianConfigError, WHITELISTED_CONFIG_FILES, is_whitelisted_config,
};
pub use save::{
    FileBaseline, ReadError, SaveError, read_single_file, save_single_file,
};
pub use scan::{EntryKind, VaultEntry, VaultListing, scan_vault};
