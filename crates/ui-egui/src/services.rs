/// Shows the selected printer's driver dialog, owned by the requesting viewport.
pub type PrintProperties = Box<dyn Fn(&mut craft::print::Job, &egui::Context, egui::ViewportId) -> Result<bool, String>>;

/// A physical form advertised by a system queue. CUPS also supplies its exact submission key.
pub struct PrintPaper {
    pub name: String,
    pub size: (f32, f32),
    pub media: Option<String>,
}

/// Platform services injected by the host. Files, the clipboard, animations and preferences
/// reach the app through the framework's host, not through here.
#[derive(Default)]
pub struct Services {
    /// Printing: the print job layer over the host's jobs (desktop printers, the browser's print
    /// dialog on the web).
    pub print: Option<craft::print::spool::Spool>,
    /// Windows: per-job printer properties. The host resolves the viewport's native owner.
    pub print_properties: Option<PrintProperties>,
    /// Reads the selected queue's forms on a worker. Browser hosts leave this unset.
    pub print_papers: Option<fn(&str) -> Vec<PrintPaper>>,
    /// Web: told whether the document has unsaved changes after each pass, for the browser's
    /// leave-page guard (`beforeunload` runs between frames and can't ask the app).
    pub on_dirty: Option<Box<dyn Fn(bool)>>,
    /// Web: keep a font the user added (stored file name, original bytes) for the next visit
    /// (#582). Desktop fonts are stored by the font database itself, in the app's font folder.
    pub store_font: Option<Box<dyn Fn(&str, &[u8])>>,
    /// Web: forget a stored font (its stored file name) once the user removes it.
    pub forget_font: Option<Box<dyn Fn(&str)>>,
    /// Desktop: refresh the picker catalog after the private font store gains or loses a file.
    pub refresh_user_fonts: Option<Box<dyn Fn()>>,
    /// Web: request browser to query and load local installed fonts (`window.queryLocalFonts()`).
    pub load_system_fonts: Option<Box<dyn Fn(std::collections::BTreeSet<String>)>>,
    /// Desktop: File › Options › General › Make WordCraft the default for Word documents (#295),
    /// only from that button (never a programmatic command). Windows opens the Settings app's
    /// Default apps page (apps can't set defaults themselves); Linux and BSD set it with
    /// `xdg-mime`. `None` (web, macOS) hides the button; macOS shows how to do it in Finder
    /// instead. An error means nothing changed.
    #[cfg(not(target_arch = "wasm32"))]
    pub make_default_app: Option<Box<dyn Fn() -> Result<craft::platform::default_app::DefaultApp, craft::platform::default_app::DefaultAppError>>>,
    /// Desktop: the app's own user templates folder (`Templates` in the settings folder, #2852),
    /// used while File › Options names none. File › New lists personal templates from it and Save
    /// as Word Template starts in it. `None` (web) hides personal templates.
    pub templates_dir: Option<std::path::PathBuf>,
    /// Files the system asked the app to open, and files dropped on a window, read once per frame.
    pub intake: Option<craft::platform::open::FileIntake>,
    /// Desktop (Linux/BSD): publish `text` to the X11/Wayland primary selection (#6473).
    pub set_primary_text: Option<Box<dyn Fn(&str) -> bool>>,
    // //// Neoffice — web: the ribbon and menu Paste read the system clipboard the browser's way, asynchronously, when the
    // host has no `clipboard_text` (crate::browser_clipboard). Upstream pastes the document's own copy there: text copied in
    // another program never came in from the Paste button or the right-click menu (only Ctrl+V brought it).
    /// Web: start reading the system clipboard for the ribbon and menu Paste; what was read arrives in the inbox given.
    pub read_clipboard_async: Option<Box<dyn Fn(crate::browser_clipboard::ClipboardInbox)>>,
    // //// Neoffice — the connection of the Nora assistant pane. Nora (the agent) lives on the Neoffice
    // server, so the pane needs the host's session and credentials to reach her: the host makes the HTTP
    // call and delivers the answer through `nora_inbox`. Without one (every build today) the pane says
    // that Nora isn't available and offers no text box.
    /// Make one call for the Nora pane: a `POST` of a JSON body to a path of the Neoffice instance. The
    /// host adds the origin and the credentials of its session.
    pub nora_http: Option<Box<dyn Fn(craft_nora::HttpRequest)>>,
    /// The answers to [`Services::nora_http`], delivered asynchronously by the host.
    pub nora_inbox: Option<NoraInbox>,
    // //// Neoffice — the file a hosting page named with the document it opened (the Drive's file id), which the Nora
    // pane tells Nora with each message about that document. Without one (every other build) the pane names no file.
    /// The hosting page's last file: its name, and its id for it when it named one.
    pub nora_file: Option<NoraFile>,
    // //// Neoffice — the host opens a page of the person's instance for the pane (a card's Open, a link of a reply):
    // the path only (`/drive/f/…`), already checked by craft-nora (`instance_path`); the host knows the instance. Without
    // it the pane shows a link as its words.
    /// Open a page of the person's instance, by its path, the host's own way.
    pub nora_open: Option<Box<dyn Fn(&str)>>,
    // //// Neoffice — the host carries a dictation to the server (`nora.api.stt.transcribe`, with the person's credentials):
    // the pane then offers its microphone, where the browser can record. Off for every other build.
    pub nora_dictation: bool,
    // //// Neoffice — what a hosting page (the Drive of the Suite, Neodesk's window) changes about the editor: a text
    // file the person opened is saved as text rather than turned into a Word document, the links to the upstream
    // project's community (Discord) are not shown, and the page, not the editor, opens documents. All off, as
    // upstream has them, for every other build.
    /// A document opened from a text file (`.txt`, `.md`) is saved under its own name and in its own format.
    pub keep_text_format: bool,
    /// Hide the links to the upstream project's community (Discord).
    pub hide_community_links: bool,
    // //// Neoffice — see above: the page opens the documents.
    /// The hosting page opens, creates and closes documents, and is the only window: File › Home, New and Open are
    /// not offered, and a command that would open, replace, close or switch to another document (or open another
    /// window) is refused (the page's own file still opens). It also stores what the editor saves ([`crate::host_saves`]).
    pub host_owns_documents: bool,
    // //// Neoffice — added.
    /// Web: the author to keep in the preferences in place of the one who signs the visit (a hosting page's
    /// `?author=`); `None` keeps the one who signs. The app asks as it writes its preferences ([`crate::WordApp::prefs`]):
    /// v0.22.0's web shell put the name back after each save, so a hosted editor saved twice a frame, and each save asks for
    /// another frame: it never rested.
    pub stored_author: Option<Box<dyn Fn(&str) -> Option<String>>>,
    // //// Neoffice — the files the hosting page hands over, apart from `intake` (what the person picks or drops): only
    // these open with the guard of `host_owns_documents` lifted.
    /// The files a hosting page sends to be the document, delivered asynchronously like the files of [`Services::intake`].
    pub host_inbox: Option<Inbox>,
    // //// Neoffice — the hosting page hears that its file did not open: it says so and offers the file, rather than leave
    // //// the empty document on its page (a .doc the reader refused showed as « Document1 », 0 words, in the Drive).
    /// Web: told when a file of [`Services::host_inbox`] did not open, with its name and the reason. A file that asks
    /// for its password is not told, nor later when the password dialog is cancelled or refuses the password.
    pub host_open_failed: Option<Box<dyn Fn(&str, &str)>>,
    // //// Neoffice — the hosting page says the file it sends is an import: it keeps that file as it is, and a Save makes the
    // editor's own type next to it. Without it a Save of an .odt or .rtf came back under its own name and format, which the
    // Drive of the Suite refuses for an import (the person had to find Save As).
    /// Web: set from each file of [`Services::host_inbox`]: the page sent it as an import (`imported`), so that Save writes
    /// a `.docx` under the document's name, as for a `.doc`, once and for all (the document is then that file).
    pub host_import: Option<HostImport>,
    // //// Neoffice — the hosting page says the person may only read the file it sends: they could type in it, and nothing was kept.
    /// Web: set from each file of [`Services::host_inbox`]: the page sent it for reading only (`readOnly`), so that the
    /// document it opens refuses every change (`Session::view_only`).
    pub host_view_only: Option<HostViewOnly>,
}

// //// Neoffice — the page's files, delivered asynchronously (`Services::host_inbox`): name and bytes. Upstream's own type of that name
// left with v0.22.0 (its files come through `craft::platform::open::FileIntake`).
/// Files a hosting page delivers asynchronously.
pub type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

// //// Neoffice — answers to the Nora pane's calls, delivered asynchronously by the host like `Inbox`.
pub type NoraInbox = std::sync::Arc<std::sync::Mutex<Vec<craft_nora::HttpResponse>>>;
// //// Neoffice — the file the hosting page sent last, and its id for it (`Services::nora_file`).
pub type NoraFile = std::sync::Arc<std::sync::Mutex<Option<(String, Option<String>)>>>;

// //// Neoffice — whether the hosting page's last file is an import (`Services::host_import`).
pub type HostImport = std::sync::Arc<std::sync::atomic::AtomicBool>;
// //// Neoffice — whether the hosting page's last file is for reading only (`Services::host_view_only`).
pub type HostViewOnly = std::sync::Arc<std::sync::atomic::AtomicBool>;
