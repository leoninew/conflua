pub mod images;
pub mod preferences;
pub mod read_cursors;
pub mod ui_order;

pub use images::{LocalImageStore, DEFAULT_MAX_IMAGE_BYTES};
pub use preferences::PreferencesStore;
pub use read_cursors::{
    ChannelMessageHeadWithSeen, ReadCursorsLoadState, ReadCursorsSnapshot, ReadCursorsStore,
};
pub use ui_order::UiOrderStore;

use std::fs::File;
use std::io::Write;
use std::path::Path;

use conflua_domain::domain_error::DomainError;

pub(crate) fn random_hex_16() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::getrandom(&mut bytes);
    hex::encode(bytes)
}

/// Atomically persist UTF-8 bytes to `target` via sibling temp file + sync_all + rename.
pub(crate) fn atomic_write_bytes(
    target: &Path,
    bytes: &[u8],
    error_code: &str,
) -> Result<(), DomainError> {
    let parent = target.parent().ok_or_else(|| {
        DomainError::unavailable(
            error_code,
            format!("Invalid target path: {}", target.display()),
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|err| {
        DomainError::unavailable(error_code, format!("Unable to create directory: {err}"))
    })?;
    let temp_name = format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("conflua"),
        random_hex_16()
    );
    let temp_path = parent.join(temp_name);
    let result = (|| -> std::io::Result<()> {
        let mut file = File::create(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp_path, target)?;
        Ok(())
    })();
    if let Err(err) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(DomainError::unavailable(
            error_code,
            format!("Unable to save file: {err}"),
        ));
    }
    Ok(())
}
