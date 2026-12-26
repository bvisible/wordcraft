// //// Neoffice — added file (no upstream equivalent): our own host bridge. Since v0.18.0 upstream's `host.rs` is a thin layer on
// `craft-web-host`, the bridge shared by the Craft apps; this file is the one the Neoffice hosts (the Suite's Drive, Neodesk's window) talk to,
// with the answers to a save, the page's file id and the page's inbox that the shared bridge has no equivalent for (NEOFFICE_FORK_MARKERS.md).
//! The `postMessage` bridge to a same-origin parent page (`?host=parent`), for pages that embed
//! WordCraft in an `<iframe>` and keep its files (a Nextcloud app, a personal file server). The
//! same messages as GridCraft's and PdfCraft's bridges; each is a plain object with a `type`:
//!
//! - `wordcraft:ready` (to the parent): `{ version, savesImports }`, sent once the app is running and
//!   listening; send a file now. //// Neoffice — `savesImports: true`: this build honours `imported` below.
//! - `wordcraft:open` (from the parent): `{ name, bytes }`, bytes an `ArrayBuffer` or
//!   `Uint8Array`. It opens like a document picked with File › Open or dropped on the window.
//!   //// Neoffice — it arrives in an inbox of its own (`Services::host_inbox`): it is the only file that may replace
//!   the document, a document the person picks or drops is refused (`Services::host_owns_documents`). And one more
//!   field, `id`: the page's own name for the file (the Drive's file id), which the Nora pane tells Nora with each
//!   message about that document (`Services::nora_file`); a page that sends none changes nothing. And `imported`
//!   (`true`): the page keeps this file as it is, so Save writes a `.docx` under the document's name, a new file, as for
//!   a `.doc`, instead of the opened `.odt` or `.rtf` under its own name (`Services::host_import`). And `readOnly` (`true`): the
//!   person may only read this file, so the document refuses every change; reading, finding, copying, zooming and
//!   exporting stay (`Services::host_view_only`). A page that does not send it opens a document that can be changed.
//! - `wordcraft:save` (to the parent): `{ name, saveAs, bytes }` (a transferred `ArrayBuffer`) for
//!   every file WordCraft would otherwise download. The parent stores it and reports failures
//!   itself. `saveAs` says whether the file becomes the document's file:
//!   - Save: `false`. It writes the opened file under its own name and format, as the desktop
//!     app does. A name the parent never sent (an untitled document, an imported .doc saved as
//!     .docx) is a new file: `true`, as for Save As.
//!   - Save As, and File › Export to another document format (which runs Save As): `true` for a
//!     format that keeps everything (.docx and the other Word packages, .odt, .rtf). The document
//!     is now that file; the next Save sends its name with `false`.
//!   - Save As or Export to a format that doesn't (PDF, Markdown, plain text), Export as PDF and
//!     Export Page as PNG: `false`. They are copies; the document's file stays the same.
//! - `wordcraft:saved` (from the parent): `{ name, ok, error }`. //// Neoffice's addition, upstream's bridge has no
//!   answer to a save: how storing `name` went. Each save handed over is a save that finishes later, on upstream's
//!   saves in flight (`wordcraft_ui_egui::host_saves`): until the parent answers it is not confirmed (the
//!   leave-page guard of the parent warns); `ok: false` marks the document unsaved again and says why in the status
//!   bar; a later `ok: true` for a save already refused marks it saved again when it has not changed since it was
//!   handed over (a refused save the user then settled, by replacing the other version, ends there). The Drive of the
//!   Suite and Neodesk answer every save.
//! - `wordcraft:openFailed` (to the parent): `{ name, error }`. //// Neoffice's addition: the file the parent sent did not
//!   open (a reader refused it), with the reason; the parent says so instead of leaving the empty document on its page.
//!   Not sent for a file that asks for its password, nor when that dialog is later cancelled.
//! - `wordcraft:dirty` (to the parent): `{ dirty }` whenever unsaved changes appear or go away.
//! - `wordcraft:failed` (to the parent): `{ error }` when the app couldn't start.
//!
//! Only the parent window on the page's own origin is heard or answered. In host mode the parent
//! guards leaving the page, and `?author=` names the user for comments and tracked changes.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use craft::host::{FileError, Files, PendingPick, PickId, PickRequest, Picked, WriteIntent};
use craft::platform::browser_files::BrowserFiles;

use wasm_bindgen::JsCast as _;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;
// //// Neoffice — the tickets of the saves handed to the page, and the page's file named for Nora's pane.
use wordcraft_ui_egui::host_saves::HostSaves;
use wordcraft_ui_egui::{HostImport, HostViewOnly, Inbox, NoraFile, Services, WordApp};

/// The longest user name taken from `?author=`.
const MAX_AUTHOR_CHARS: usize = 200;

/// The name of a save that has none.
const DEFAULT_NAME: &str = "Document.docx";

thread_local! {
    /// The page's bridge, for [`HostedFiles`]: `Files` is `Send + Sync` but the page's windows are not. The browser runs
    /// everything on one thread, so a save, called in the pass of the user's gesture, reaches it here.
    static BRIDGE: RefCell<Option<Bridge>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct Bridge {
    window: web_sys::Window,
    parent: web_sys::Window,
    origin: String,
}

impl Bridge {
    /// `None` when the page isn't framed (there is no parent to talk to), or when the parent is
    /// on another origin: messages only go to this origin, so the browser would drop every save
    /// without an error while the document showed as saved.
    pub fn new() -> Option<Self> {
        let window = web_sys::window()?;
        let parent = window.parent().ok().flatten()?;
        if js_sys::Object::is(&parent, &window) {
            return None;
        }
        let origin = window.location().origin().ok()?;
        // An opaque origin (a `file://` page in some browsers) can't be a `postMessage` target.
        if origin == "null" {
            return None;
        }
        // Reading another origin's location throws, which is `None` too.
        if parent.location().origin().ok()? != origin {
            return None;
        }
        Some(Self { window, parent, origin })
    }

    /// Hand saved and exported files to the parent instead of downloading them, report unsaved
    /// changes to it, and hear the files it sends.
    // //// Neoffice — and its answers to the saves, which end those [`HostedFiles`] handed over (`saves`); the shell settles
    // the parent's late answers with the same `saves`.
    pub fn connect(&self, services: &mut Services, saves: HostSaves, ctx: egui::Context) {
        // //// Neoffice — a page that frames the editor has its own Drive and its own community: a text file is saved as
        // text, and the upstream project's links are not shown (`Services::keep_text_format`, `hide_community_links`).
        services.keep_text_format = true;
        services.hide_community_links = true;
        // //// Neoffice — and it opens the documents: no Home, New or Open in the editor, no other document opened or
        // closed, no other window (`Services::host_owns_documents`).
        services.host_owns_documents = true;
        // //// Neoffice — the page's name for each file it sends, which Nora's pane reads (`nora_pane::named_file`).
        let file = NoraFile::default();
        services.nora_file = Some(file.clone());
        // //// Neoffice — the page's files go to their own inbox: only they open with the guard of `host_owns_documents`
        // lifted, never a document the person picks or drops (`Services::host_inbox`).
        let inbox = Inbox::default();
        services.host_inbox = Some(inbox.clone());
        // //// Neoffice — whether the page sent its file as an import (`Services::host_import`).
        let import = HostImport::default();
        services.host_import = Some(import.clone());
        // //// Neoffice — whether the page sent its file for reading only (`Services::host_view_only`).
        let view_only = HostViewOnly::default();
        services.host_view_only = Some(view_only.clone());
        self.listen(inbox, file, (import, view_only), saves, ctx);
        BRIDGE.with(|b| *b.borrow_mut() = Some(self.clone()));
        // //// Neoffice — the page's file that did not open is said to the page (`Services::host_open_failed`).
        let bridge = self.clone();
        services.host_open_failed = Some(Box::new(move |name: &str, error: &str| {
            bridge.send(&[("type", "wordcraft:openFailed".into()), ("name", name.into()), ("error", error.into())]);
        }));
        let bridge = self.clone();
        let reported: Rc<Cell<Option<bool>>> = Rc::default();
        services.on_dirty = Some(Box::new(move |dirty: bool| {
            if reported.get() != Some(dirty) && bridge.send(&[("type", "wordcraft:dirty".into()), ("dirty", dirty.into())]) {
                reported.set(Some(dirty));
            }
        }));
    }

    /// `?author=`: the host's name for the user signs comments and tracked changes.
    pub fn set_author(app: &mut WordApp, author: &str) {
        let author: String = author.trim().chars().take(MAX_AUTHOR_CHARS).collect();
        if !author.is_empty() {
            app.session.author = author;
        }
    }

    pub fn post_ready(&self) {
        // //// Neoffice — `savesImports`: the page may send `imported` and count on Save making the `.docx`.
        self.send(&[("type", "wordcraft:ready".into()), ("version", env!("CARGO_PKG_VERSION").into()), ("savesImports", true.into())]);
    }

    /// The app couldn't start (no WebGPU or WebGL2, for example): let the parent say so.
    pub fn post_failed(&self, error: &str) {
        self.send(&[("type", "wordcraft:failed".into()), ("error", error.into())]);
    }

    // //// Neoffice — returns the file name handed over (the name the parent's answer gives), for the ticket.
    fn post_save(&self, path: &str, bytes: &[u8], save_as: bool) -> Result<String, String> {
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
        let buffer = js_sys::Uint8Array::from(bytes).buffer();
        let message = message(&[
            ("type", "wordcraft:save".into()),
            ("name", name.as_str().into()),
            ("saveAs", save_as.into()),
            ("bytes", buffer.clone().into()),
        ])
        .ok_or_else(|| "couldn't build the message".to_string())?;
        // //// Neoffice — the name handed over is the Ok value, for the ticket (see above).
        self.parent
            .post_message_with_transfer(&message, &self.origin, &js_sys::Array::of1(&buffer))
            .map_err(|e| e.as_string().unwrap_or_else(|| format!("{e:?}")))?;
        Ok(name)
    }

    /// Hear `wordcraft:open` from the parent and queue the file like a dropped one.
    // //// Neoffice — and `wordcraft:saved`, its answers to the saves; `import` takes `imported` of each file, `view_only` its `readOnly`.
    fn listen(&self, inbox: Inbox, file: NoraFile, (import, view_only): (HostImport, HostViewOnly), saves: HostSaves, ctx: egui::Context) {
        let parent = self.parent.clone();
        let origin = self.origin.clone();
        let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
            if event.origin() != origin || !event.source().is_some_and(|s| js_sys::Object::is(&s, &parent)) {
                return;
            }
            let data = event.data();
            // //// Neoffice — a match, for the parent's second message (`wordcraft:saved`) beside `wordcraft:open`.
            match string(&data, "type").as_deref() {
                Some("wordcraft:open") => {
                    let name = string(&data, "name").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Document.docx".to_string());
                    let Some(bytes) = bytes(&data) else { return };
                    // //// Neoffice — the page's name for the file (the Drive's file id), for Nora's pane.
                    *file.lock().unwrap_or_else(|e| e.into_inner()) = Some((name.clone(), string(&data, "id")));
                    // //// Neoffice — only an explicit `true`: a page that does not know the field changes nothing.
                    let said = |key: &str| js_sys::Reflect::get(&data, &JsValue::from_str(key)).ok().and_then(|v| v.as_bool()) == Some(true);
                    import.store(said("imported"), std::sync::atomic::Ordering::Relaxed);
                    view_only.store(said("readOnly"), std::sync::atomic::Ordering::Relaxed);
                    inbox.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
                }
                // //// Neoffice — how storing a file went: it ends the ticket of the save (`host_saves`).
                Some("wordcraft:saved") => {
                    let name = string(&data, "name").unwrap_or_default();
                    if js_sys::Reflect::get(&data, &JsValue::from_str("ok")).ok().and_then(|ok| ok.as_bool()) != Some(false) {
                        saves.answered(&name, Ok(()));
                    } else {
                        let error = string(&data, "error").filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "the page did not say why".to_string());
                        log::error!("the hosting page could not save {name}: {error}");
                        saves.answered(&name, Err(error));
                    }
                }
                // //// Neoffice — any other message is not ours to hear (upstream's bridge heard `wordcraft:open` alone).
                _ => return,
            }
            ctx.request_repaint();
        });
        if self.window.add_event_listener_with_callback("message", on_message.as_ref().unchecked_ref()).is_ok() {
            // The listener lives as long as the page.
            on_message.forget();
        }
    }

    /// Post a message to the parent; false if it couldn't be sent.
    fn send(&self, fields: &[(&str, JsValue)]) -> bool {
        message(fields).is_some_and(|m| self.parent.post_message(&m, &self.origin).is_ok())
    }
}

fn message(fields: &[(&str, JsValue)]) -> Option<js_sys::Object> {
    let m = js_sys::Object::new();
    for (key, value) in fields {
        js_sys::Reflect::set(&m, &JsValue::from_str(key), value).ok()?;
    }
    Some(m)
}

fn string(data: &JsValue, key: &str) -> Option<String> {
    js_sys::Reflect::get(data, &JsValue::from_str(key)).ok()?.as_string()
}

/// The largest document taken from the page, refused before it is copied into the app's memory (the length of the page's own
/// bytes, not a claim): upstream's shared bridge (`craft-web-host`) has the same limit since v0.18.0.
const MAX_OPEN_BYTES: u32 = 512 << 20;

/// `bytes` as an `ArrayBuffer` or `Uint8Array`, unless it is over [`MAX_OPEN_BYTES`].
fn bytes(data: &JsValue) -> Option<Vec<u8>> {
    let bytes = js_sys::Reflect::get(data, &JsValue::from_str("bytes")).ok()?;
    let length =
        if let Some(array) = bytes.dyn_ref::<js_sys::Uint8Array>() { array.length() } else { bytes.dyn_ref::<js_sys::ArrayBuffer>()?.byte_length() };
    if length > MAX_OPEN_BYTES {
        log::warn!("the page's file is {length} bytes, over the {} MiB limit: not opened", MAX_OPEN_BYTES >> 20);
        return None;
    }
    if let Some(array) = bytes.dyn_ref::<js_sys::Uint8Array>() { Some(array.to_vec()) } else { Some(js_sys::Uint8Array::new(&bytes).to_vec()) }
}

/// The files of a hosted editor: reads go to the browser's files; a save, and every file that would be downloaded, goes to
/// the page.
// //// Neoffice — as upstream's `HostedFiles`, but a save stays unanswered until the page says how storing it went
// (`HostSaves`): upstream's says "saved" as soon as the file is handed over.
pub struct HostedFiles {
    inner: Arc<BrowserFiles>,
    saves: HostSaves,
}

impl HostedFiles {
    /// Hosted files over the browser's; `saves` is what the bridge hears the page's answers with.
    pub fn new(inner: Arc<BrowserFiles>, saves: HostSaves) -> Self {
        Self { inner, saves }
    }
}

impl Files for HostedFiles {
    fn pick(&self, request: PickRequest) -> PickId {
        self.inner.pick(request)
    }

    fn take_answer(&self, id: PickId) -> Option<Picked> {
        self.saves.take(id).or_else(|| self.inner.take_answer(id))
    }

    fn forget(&self, id: PickId) {
        if !self.saves.forget(id) {
            self.inner.forget(id);
        }
    }

    fn pending_pick(&self) -> Option<PendingPick> {
        self.inner.pending_pick()
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, FileError> {
        self.inner.read(path)
    }

    fn write(&self, path: &Path, bytes: &[u8], intent: WriteIntent) -> Result<bool, FileError> {
        self.inner.write(path, bytes, intent)
    }

    fn last_folder(&self, purpose: &str) -> Option<PathBuf> {
        self.inner.last_folder(purpose)
    }

    fn save(&self, request: PickRequest, bytes: Vec<u8>) -> PickId {
        let name = request.file_name.clone().unwrap_or_else(|| DEFAULT_NAME.to_string());
        // The browser's files own the id space: a Folder pick opens no picker there and only yields an id, released and
        // reused for this save.
        let id = self.inner.pick(PickRequest::folder("hosted-save"));
        self.inner.forget(id);
        let sent = BRIDGE.with(|b| match b.borrow().as_ref() {
            Some(bridge) => bridge.post_save(&name, &bytes, request.save_as),
            None => Err("no hosting page".to_string()),
        });
        match sent {
            Ok(name) => self.saves.handed(id, &name, request.save_as),
            Err(error) => self.saves.failed(id, error),
        }
        id
    }

    /// The page opens the documents. A picture, a font or a recipient list is still picked in the browser.
    fn can_pick(&self) -> bool {
        self.inner.can_pick()
    }

    fn browser_saves(&self) -> bool {
        true
    }
}
