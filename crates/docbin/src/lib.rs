//! WordCraft adapter for reading Word 97-2003 binary documents (`.doc`, [MS-DOC]).
//!
//! The file-format implementation lives in `craft-doc-binary`. This crate adapts the shared
//! model to WordCraft's application model while keeping the public read and password APIs stable.
//! Stories are converted paragraph by paragraph, and embedded media buffers are moved without a
//! full-document serialization copy.
//!
//! [MS-DOC]: https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/

mod model_bridge;

pub use craft_doc_binary::DocbinError;
pub use model_bridge::from_shared_model;

/// Whether the input is a readable Word 97-2003 document protected by a password.
pub fn is_encrypted(bytes: &[u8]) -> bool {
    // //// Neoffice — the copy with an unused MiniFAT marked free too (see read_with_password).
    craft_doc_binary::is_encrypted(bytes)
        || wordcraft_doc::cfb_guard::repair_unused_minifat(bytes).is_some_and(|repaired| craft_doc_binary::is_encrypted(&repaired))
}

/// Read a Word 97-2003 binary document into WordCraft's document model.
pub fn read(bytes: &[u8]) -> Result<wordcraft_doc::Document, DocbinError> {
    read_with_password(bytes, None)
}

/// Read a document that may be password-protected, preserving the shared reader's diagnostics.
pub fn read_with_password(bytes: &[u8], password: Option<&str>) -> Result<wordcraft_doc::Document, DocbinError> {
    // //// Neoffice — when the compound file is refused, once more with a MiniFAT no stream uses marked free
    // //// (cfb_guard::repair_unused_minifat): macOS's `textutil -convert doc` leaves one full of zeros, and such a .doc opened
    // //// as an empty document. The error is the first one when the repaired copy does not open either. Upstream moved the
    // //// reader to craft-doc-binary (v0.19.0), so the retry wraps it here; drop it when the shared reader opens such a file.
    let shared = match craft_doc_binary::read_with_password(bytes, password) {
        Ok(shared) => shared,
        Err(first @ DocbinError::Container(_)) => match wordcraft_doc::cfb_guard::repair_unused_minifat(bytes) {
            Some(repaired) => craft_doc_binary::read_with_password(&repaired, password).map_err(|_| first)?,
            None => return Err(first),
        },
        Err(e) => return Err(e),
    };
    from_shared_model(shared)
}

#[cfg(test)]
mod tests;
