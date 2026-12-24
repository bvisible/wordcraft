//! Ribbon widgets: the font box and the command hint.

pub(crate) mod font_box;
mod hint;
// //// Neoffice — the browser's font list (web_catalog.rs).
#[cfg(any(test, target_arch = "wasm32"))]
mod web_catalog;

pub(crate) use font_box::{font_box, font_picker};
pub(crate) use hint::command_hint;

#[cfg(test)]
mod tests;
