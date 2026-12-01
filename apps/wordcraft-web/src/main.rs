//! WordCraft in the browser.
//!
//! Runs the same [`wordcraft_ui_egui::WordApp`] as the desktop app through eframe's web runner
//! (wgpu: WebGPU where available, WebGL2 otherwise). Build with `trunk build --release` from this
//! directory (output in `dist/web`).
//!
//! Differences from the desktop app: no TCP control channel; Open and Insert › Pictures use the
//! browser file picker (bytes arrive through `Services::inbox`); Save and Export download.
//! Preferences (theme, interface size, editing options…) are kept in `localStorage` (`prefs`).
//! URL flags: `?webgl` forces WebGL2; `?sample` opens the sample document.
//! `?host=parent` (inside an `<iframe>`) talks to a same-origin parent page instead: it sends the
//! document to open and stores what WordCraft saves (`host`). A page can also host WordCraft in
//! its own document (no iframe) with `data-host="page"` on the canvas, talking over DOM
//! `CustomEvent`s on the canvas. `&author=` names the user for comments and tracked changes in
//! either host mode.
//! //// Neoffice — this fork keeps its own bridge (`host.rs`), `?host=parent` only: no `data-host="page"` mode, and no
//! `window.wordcraft` command API in a hosted editor (`api_policy`).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(any(target_arch = "wasm32", test))]
mod prefs;
#[cfg(any(target_arch = "wasm32", test))]
mod save_fallback;
// //// Neoffice — added modules: the page's URL flags, read as parameters by name (flags.rs), and where the Nora pane's
// calls may go (nora_origin.rs). Their rules are plain Rust, built for the tests as well, so that they are tested natively.
#[cfg(any(target_arch = "wasm32", test))]
mod flags;
#[cfg(any(target_arch = "wasm32", test))]
mod nora_origin;
// //// Neoffice — added module: when upstream's page command API may be installed (never in a hosted editor), tested natively.
#[cfg(any(target_arch = "wasm32", test))]
mod api_policy;
// //// Neoffice — added module: a link the editor opens goes to a tab of its own, never in the editor's place (links.rs).
#[cfg(any(target_arch = "wasm32", test))]
mod links;

#[cfg(target_arch = "wasm32")]
mod api;
#[cfg(target_arch = "wasm32")]
mod host;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("wordcraft-web only runs in the browser: build it with `trunk build --release` in apps/wordcraft-web");
}
