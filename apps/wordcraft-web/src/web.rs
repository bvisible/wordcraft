//! The browser shell: the framework host (files, intake, clipboard, print, settings), the
//! unsaved-changes guard and the eframe web runner.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use craft::automation::control::ControlChannel;
use craft::host::{Files, Host, Wake};
use craft::platform::appearance::SystemReader;
use craft::platform::browser_files::BrowserFiles;
use craft::platform::clipboard::{Clipboard, ClipboardError, EventClipboard, Flavor, LateOffers, TEXT};
use craft::platform::open::{DroppedFile, FileIntake, IntakeSender};
use craft::print::spool::Spool;
use craft::settings::SharedSettings;
use craft::ui::InstallSpec;
use craft::ui::shell::embed;
use craft::window::system::NoWindows;
use wasm_bindgen::JsCast as _;
use wordcraft_engine::Session;
use wordcraft_ui_egui::prefs::Prefs;
use wordcraft_ui_egui::{Services, WordApp};

// //// Neoffice — the browser's read of the clipboard for the ribbon and menu Paste (read_clipboard).
use wordcraft_ui_egui::browser_clipboard::{ClipboardInbox, ClipboardRead};

mod font_store;
mod local_font_status;
// //// Neoffice — added module: the Nora pane's connection (a `fetch` with the page's own session).
mod nora;
const CANVAS_ID: &str = "wordcraft_canvas";
const LOADING_ID: &str = "wordcraft_loading";

pub fn start() {
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
            log::error!("missing <canvas id=\"{CANVAS_ID}\">");
            return;
        };
        // `?host=parent`: a same-origin page framing WordCraft opens documents in it and stores
        // what it saves (`host`). That page guards leaving it, so this one doesn't.
        // //// Neoffice — upstream's v0.18 bridge is `craft-web-host`'s (`Bridge::detect(&canvas)`, which adds `data-host="page"`, a
        // page that runs the editor in its own document); ours is kept: `wordcraft:saved`, the page's file id, the page's inbox and
        // the flags a hosted editor sets (`host.rs`). A canvas with `data-host="page"` is not a hosted editor here.
        let bridge = if query_param("host").as_deref() == Some("parent") { crate::host::Bridge::new() } else { None };
        let app_bridge = bridge.clone();
        let dirty = Rc::new(Cell::new(false));
        let mut options = eframe::WebOptions::default();
        // //// Neoffice — the URL's flags, read by name as URL parameters (`crate::flags`): upstream found `webgl` and
        // `sample` anywhere in the query, so `?author=webgl-fan` turned WebGL on and `?nora=https://sample.example`
        // opened the sample document.
        let flags = crate::flags::Flags::of(&query());
        // //// Neoffice — the interface's language: the one the page names (`?lang=`, else `?locale=`, which the Drive of
        // the Suite sets to the person's), before anything asks for the system's; without one, the browser's.
        wordcraft_ui_egui::i18n::set_page_language(flags.language_tags());
        if flags.webgl
            && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
        {
            create.instance_descriptor.backends = eframe::wgpu::Backends::GL;
        }
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    if let Some(rs) = &cc.wgpu_render_state {
                        log::info!("wordcraft-web: wgpu backend {:?}", rs.adapter.get_info().backend);
                    }
                    let ctx = cc.egui_ctx.clone();
                    // Fonts the user added on an earlier visit (#582); the app notices them arrive.
                    font_store::load_all(ctx.clone());

                    // The clipboard: the browser's paste event feeds it; a late paste (a picture read
                    // asynchronously) arrives through `late_offers`. The pass clock counts frames, so a late
                    // offer is readable in every pass of its frame.
                    let frame_ctx = ctx.clone();
                    let copy_ctx = ctx.clone();
                    let event_clipboard = EventClipboard::new(move || frame_ctx.cumulative_frame_nr(), move |flavors| copy_out(&copy_ctx, flavors))
                        .with_wake(waker(&ctx));
                    let late_offers = event_clipboard.late_offers();
                    if let Err(e) = listen_for_pasted_pictures(late_offers) {
                        log::error!("pasting pictures is unavailable: {e}");
                    }

                    // The browser's locale picks the new document's paper, the units and the
                    // decimal separator (#838).
                    let region = wordcraft_ui_egui::i18n::system_region();

                    // The stored interface language picks the fonts' script coverage, so the settings open first.
                    let (settings, report) = crate::prefs::open();
                    if report.has_problems() {
                        log::warn!("preferences: {report:?}");
                    }
                    let lang = wordcraft_ui_egui::i18n::Lang::from_pref(&settings.lock().get().language);
                    let spec = InstallSpec::new(craft::host::target::ShellInfo::current(), Arc::new(NoWindows))
                        .app_id("wordcraft")
                        .system(SystemReader::start(waker(&ctx)))
                        .clipboard(Clipboard::new(event_clipboard));
                    if let Err(e) = embed::install(&ctx, spec, &wordcraft_ui_egui::ui_fonts(lang)) {
                        log::error!("wordcraft-web: the UI runtime did not install: {e:?}");
                    }

                    // Files: the browser's pickers and downloads; a host page stores what is saved instead.
                    let browser = Arc::new(BrowserFiles::new(waker(&ctx)));
                    if app_bridge.is_none()
                        && let Err(e) = guard_unload(dirty.clone(), browser.clone())
                    {
                        log::error!("no unsaved-changes guard: {e}");
                    }
                    // //// Neoffice — each save the page is handed finishes when it answers (`wordcraft:saved`), on upstream's
                    // saves in flight (`host_saves`).
                    let host_saves = app_bridge.is_some().then(wordcraft_ui_egui::host_saves::HostSaves::default);
                    let files: Arc<dyn Files> = match &host_saves {
                        Some(saves) => Arc::new(crate::host::HostedFiles::new(browser.clone(), saves.clone())),
                        None => browser.clone(),
                    };

                    let host = Arc::new(
                        Host::builder(wordcraft_ui_egui::APP)
                            .i18n(wordcraft_ui_egui::i18n::catalogs())
                            .files(files)
                            .settings(Arc::new(settings.clone()))
                            .lang(lang.craft_lang())
                            .build(),
                    );

                    let (intake, sender) = FileIntake::new(Wake::new(waker(&ctx)));

                    // In host mode the parent sends the document to edit; no sample meanwhile.
                    // //// Neoffice — `?sample` read by name (see `flags` above).
                    let sample = app_bridge.is_none() && flags.sample;
                    // A blank document is made below, once the preferences and the Normal template are in.
                    let doc = if sample { wordcraft_engine::sample::sample_document() } else { wordcraft_engine::doc::Document::new() };
                    let mut session = Session::new(doc);
                    session.system_region = region;
                    session.normal_store = Some(std::sync::Arc::new(NormalStore));
                    let messages = Rc::new(RefCell::new(Vec::new()));
                    let mut services = services(&host, ctx.clone(), dirty, messages.clone(), intake);
                    // //// Neoffice — upstream's bridge, plus what the Suite's Drive and Neodesk need of it (`host.rs`).
                    if let (Some(bridge), Some(saves)) = (&app_bridge, &host_saves) {
                        bridge.connect(&mut services, saves.clone(), ctx.clone());
                    }
                    // //// Neoffice — a page that asks for Nora (`?nora`) gets the pane, connected with the page's own
                    // session at the page's own origin (an origin `?nora=` names only as `crate::nora_origin` allows).
                    // A host that makes the calls itself (`wordcraftNoraCall`, the Drive, Neodesk) turns it on the same way.
                    let nora = nora::requested(flags.nora.as_deref()).or_else(|| nora::offered().then(String::new));
                    if let Some(origin) = &nora {
                        nora::connect(&mut services, origin.clone(), ctx.clone());
                    }
                    // //// Neoffice — who signs before the stored preferences (see below).
                    let unsigned = (session.author.clone(), session.initials.clone());
                    // //// Neoffice — upstream installs `window.wordcraft` (a control channel) on every page; an editor a page hosts is
                    // driven through its bridge alone (`api_policy`), so the channel is attached only when it was installed.
                    let requests = crate::api_policy::page_api_allowed(app_bridge.is_some()).then(|| crate::api::install(ctx.clone()));
                    let mut app = WordApp::new(session, services).with_host(host).with_settings(settings.clone());
                    if let Some(requests) = requests {
                        // //// Neoffice — only then.
                        app = app.with_control(ControlChannel::new(requests));
                    }
                    app.autosave = false;
                    app.tell_about_font_downloads();
                    // The first blank document, like every other: the Normal template's formatting
                    // (#4237), on the paper of the region chosen in File › Options, else the
                    // browser's (#838).
                    if !sample {
                        let doc = app.session.normal_document();
                        app.session.set_document(doc);
                    }
                    // //// Neoffice — open where the page offers Nora, unless the person closed it on an earlier visit
                    // (remembered in the browser, nora_pane::open_as_remembered), after the stored preferences, which would
                    // win otherwise: a pane left open on a visit that had Nora would say she isn't available on one that hasn't.
                    if let Err(e) = wordcraft_ui_egui::nora_pane::open_as_remembered(&mut app, nora.is_some()) {
                        log::error!("the Nora pane could not be set: {e}");
                    }
                    // No document to show: start on File › Home, as the desktop app does (#766).
                    // //// Neoffice — not when a hosting page sends the file to edit: it would flash File › Home first.
                    if !sample && app_bridge.is_none() {
                        app.start_screen();
                    }
                    // The host's name for the user signs this visit's work, but isn't stored as the
                    // browser's own preference, which a visit outside the host would restore.
                    // //// Neoffice — the name and initials stored on an earlier visit, perhaps someone else's on a shared browser, do
                    // not sign a hosted visit (the hosting page's `?author=` does, else the default); they stay what the browser stores.
                    if app_bridge.is_some() {
                        let own = app.session.author.clone();
                        // //// Neoffice — back to who signs without the stored preferences (see above).
                        (app.session.author, app.session.initials) = unsigned;
                        if let Some(name) = query_param("author") {
                            crate::host::Bridge::set_author(&mut app, &name);
                        }
                        // //// Neoffice — the app keeps the browser's own name as it writes its preferences (`Services::stored_author`).
                        app.services.stored_author = crate::prefs::HostAuthor::new(&app.session.author, &own)
                            .map(|rule| Box::new(move |signs: &str| rule.stored_author(Some(signs)).map(str::to_owned)) as Box<_>);
                    }
                    // //// Neoffice — the shell settles the hosting page's late answers (`host_saves`).
                    Ok(Box::new(WebShell { app, sender, messages, settings, host_saves }))
                }),
            )
            .await;
        // Ready only once the runner is up: starting can still fail after the app is made.
        if let Some(bridge) = &bridge {
            match &result {
                Ok(()) => bridge.post_ready(),
                Err(e) => bridge.post_failed(&format!("{e:?}")),
            }
        }
        if let Some(el) = document.get_element_by_id(LOADING_ID) {
            match result {
                Ok(()) => el.remove(),
                // //// Neoffice — our builds show our product's name (NEOFFICE_PRODUCT_NAME), upstream's otherwise.
                Err(e) => el.set_inner_html(&format!(
                    "<p>{} failed to start: {e:?}</p><p>A browser with WebGPU or WebGL2 is required.</p>",
                    wordcraft_ui_egui::brand::name()
                )),
            }
        }
    });
}

fn query() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

fn query_param(key: &str) -> Option<String> {
    web_sys::UrlSearchParams::new_with_str(&query()).ok()?.get(key)
}

/// A wake that asks `ctx` for a frame; callable from any task.
fn waker(ctx: &egui::Context) -> impl Fn() + Send + Sync + Clone + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

/// The clipboard's copy path: eframe's own text copy is the browser's only write.
fn copy_out(ctx: &egui::Context, flavors: &[Flavor]) -> Result<usize, ClipboardError> {
    let (index, text) = flavors.iter().enumerate().find(|(_, f)| f.mime == TEXT).ok_or(ClipboardError::NoFormat)?;
    ctx.copy_text(String::from_utf8_lossy(&text.data).into_owned());
    Ok(index)
}

/// Wraps the app to read dropped files asynchronously (browsers can't read them synchronously)
/// and feed them through the intake.
struct WebShell {
    app: WordApp,
    sender: IntakeSender,
    messages: Rc<RefCell<Vec<String>>>,
    settings: SharedSettings<Prefs>,
    // //// Neoffice — the saves handed to the hosting page (`?host=parent`), when a page hosts the editor.
    host_saves: Option<wordcraft_ui_egui::host_saves::HostSaves>,
}

impl eframe::App for WebShell {
    /// Runs one browser frame: forwards queued host messages to the status bar, advances the app,
    /// then ticks the settings store, which writes changed preferences to browser storage at once
    /// (a reload or closed tab never runs an exit path). The browser has no window-close path.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let msgs = std::mem::take(&mut *self.messages.borrow_mut());
        for msg in msgs {
            self.app.status(msg);
        }
        // //// Neoffice — a save the hosting page stored after refusing it marks the document saved again (`host_saves`).
        if let Some(host_saves) = &self.host_saves {
            host_saves.settle(&mut self.app);
        }
        self.app.logic(ctx);
        // //// Neoffice — the hosting page's file names are not kept in the browser's storage (its Recent list: Home
        // and Open are not offered when a page hosts the editor).
        if self.host_saves.is_some() {
            self.app.ui.recent.clear();
        }
        self.settings.lock().tick(web_time::Instant::now());
    }

    /// Takes the browser's dropped files once per frame, before any pass, and spawns asynchronous
    /// byte reads into the intake (browsers can't read them synchronously); then hands the runtime's
    /// output to the app and gives the coming passes the app's input.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // //// Neoffice — a hosting page opens the documents: a document dropped on the editor would replace the one
        // the page gave it, so it is not taken (a picture, a font or a recipient list still is).
        let hosted = self.app.services.host_owns_documents;
        for f in std::mem::take(&mut raw.dropped_files) {
            let sender = self.sender.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let name = f.path().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "dropped".into());
                // //// Neoffice — a document dropped on an editor whose page opens the documents (see above).
                if hosted && wordcraft_ui_egui::opens_as_document(&name) {
                    log::info!("{name} was dropped on an editor whose page opens the documents: not taken");
                    return;
                }
                match f.bytes_async().await {
                    Ok(bytes) => {
                        let file = DroppedFile { path: None, name, bytes: Some(Arc::from(bytes)), handle: None };
                        sender.dropped(vec![file]);
                    }
                    Err(e) => log::error!("couldn't read dropped file {name}: {e}"),
                }
            });
        }
        embed::before_input(ctx, |out| self.app.frame_input(out));
        // //// Neoffice — Ctrl+Shift+V's text, which the interface drops with the paste event (browser_clipboard.rs).
        wordcraft_ui_egui::browser_clipboard::note_paste_event(&mut self.app, &raw.events);
        // //// Neoffice — what the browser read for the Paste of a text field's menu (browser_clipboard.rs).
        wordcraft_ui_egui::browser_clipboard::take_field_paste(&mut self.app, ctx, &mut raw.events);
    }

    /// Draws the app.
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // No `embed::before_ui`: it fits and routes a native window, and the page's canvas is neither.
        self.app.ui(ui);
        // //// Neoffice — a link opened this pass goes to a tab of its own: in the page's frame it would replace the editor (links.rs).
        crate::links::open_beside(ui.ctx());
    }
}

/// Largest picture pasted from the browser's clipboard (as `insert.picture` allows).
const MAX_PASTED_BYTES: f64 = (200u32 << 20) as f64;
/// Most pictures one paste inserts.
const MAX_PASTED_PICTURES: u32 = 20;

/// Pasting a picture (#45): eframe's paste handler only reads text, so a clipboard holding just
/// pictures (a screenshot, a browser's Copy Image) is read here and offered to the clipboard as a
/// late paste; the app inserts it only when the page is the edit target (#1349). A clipboard with
/// text is left to eframe.
fn listen_for_pasted_pictures(late: LateOffers) -> Result<(), String> {
    let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let late = Rc::new(late);
    let on_paste = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(move |e: web_sys::ClipboardEvent| {
        // The target is always eframe's hidden text input while the page has focus; the app decides (#1349).
        let Some(data) = e.clipboard_data() else { return };
        if !data.get_data("text").unwrap_or_default().is_empty() {
            return;
        }
        let Some(files) = data.files() else { return };
        for i in 0..files.length().min(MAX_PASTED_PICTURES) {
            let Some(file) = files.get(i) else { continue };
            if !file.type_().starts_with("image/") {
                continue;
            }
            if file.size() > MAX_PASTED_BYTES {
                log::warn!("pasted picture is larger than 200 MB; not inserted");
                continue;
            }
            let late = late.clone();
            let mime = file.type_();
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                    Ok(buf) => {
                        let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                        late.offer(vec![Flavor::new(mime, bytes)]);
                    }
                    Err(e) => log::error!("couldn't read the pasted picture: {e:?}"),
                }
            });
        }
    });
    document.add_event_listener_with_callback("paste", on_paste.as_ref().unchecked_ref()).map_err(|e| format!("{e:?}"))?;
    // The listener lives as long as the page.
    on_paste.forget();
    Ok(())
}

// //// Neoffice — added: the browser's read of the system clipboard for the ribbon and menu Paste
// (`Services::read_clipboard_async`, wordcraft_ui_egui::browser_clipboard), which upstream does not have on the web (only
// Ctrl+V brought text in).
/// Reads the system clipboard for the ribbon or a menu's Paste: its plain text and the HTML that
/// came with it, or `refused` when the browser does not read it (the person said no, a page that
/// frames the editor without `clipboard-read`, a browser without the API). The read starts in the
/// frame of the click, while it still counts as the person's gesture; what was read arrives in
/// `inbox`, and a repaint pastes it.
fn read_clipboard(inbox: ClipboardInbox, ctx: egui::Context) {
    let deliver = move |read: ClipboardRead| {
        *inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read);
        ctx.request_repaint();
    };
    let refused = ClipboardRead { refused: true, ..Default::default() };
    let Some(clipboard) = web_sys::window().map(|w| w.navigator().clipboard()).filter(|c| !c.is_undefined() && !c.is_null()) else {
        return deliver(refused);
    };
    let has = |method: &str| js_sys::Reflect::get(&clipboard, &method.into()).is_ok_and(|f| f.is_function());
    // `read` gives the HTML flavour too; a browser that only has `readText` gives the text alone.
    let (all, text_only) = if has("read") {
        (Some(clipboard.read()), None)
    } else if has("readText") {
        (None, Some(clipboard.read_text()))
    } else {
        return deliver(refused);
    };
    wasm_bindgen_futures::spawn_local(async move {
        let read = match (all, text_only) {
            (Some(all), _) => match wasm_bindgen_futures::JsFuture::from(all).await {
                Ok(items) => clipboard_items(&items).await,
                Err(e) => {
                    log::warn!("The browser did not read the clipboard: {e:?}");
                    refused
                }
            },
            (None, Some(text)) => match wasm_bindgen_futures::JsFuture::from(text).await {
                Ok(text) => ClipboardRead { text: text.as_string(), ..Default::default() },
                Err(e) => {
                    log::warn!("The browser did not read the clipboard's text: {e:?}");
                    refused
                }
            },
            (None, None) => refused,
        };
        deliver(read);
    });
}

// //// Neoffice — added: the text and HTML of what `navigator.clipboard.read()` answered (read_clipboard).
/// The first plain text and the first HTML among the clipboard's items.
async fn clipboard_items(items: &wasm_bindgen::JsValue) -> ClipboardRead {
    let mut read = ClipboardRead::default();
    for item in js_sys::Array::from(items).iter() {
        let Ok(item) = item.dyn_into::<web_sys::ClipboardItem>() else { continue };
        let types: Vec<String> = item.types().iter().filter_map(|t| t.as_string()).collect();
        for (mime, slot) in [("text/plain", &mut read.text), ("text/html", &mut read.html)] {
            if slot.is_none() && types.iter().any(|t| t == mime) {
                *slot = clipboard_text(&item, mime).await;
            }
        }
    }
    read
}

// //// Neoffice — added: one flavour of a clipboard item, as text (clipboard_items).
async fn clipboard_text(item: &web_sys::ClipboardItem, mime: &str) -> Option<String> {
    let blob = wasm_bindgen_futures::JsFuture::from(item.get_type(mime)).await.ok()?.dyn_into::<web_sys::Blob>().ok()?;
    wasm_bindgen_futures::JsFuture::from(blob.text()).await.ok()?.as_string()
}

/// `dirty` is the flag the `beforeunload` guard reads ([`guard_unload`]).
fn services(host: &Host, ctx: egui::Context, dirty: Rc<Cell<bool>>, messages: Rc<RefCell<Vec<String>>>, intake: FileIntake) -> Services {
    // //// Neoffice — the ribbon and menu Paste read the system clipboard (read_clipboard).
    let clipboard_ctx = ctx.clone();
    let font_ctx = ctx;
    let font_messages = messages;
    Services {
        // //// Neoffice — see read_clipboard.
        read_clipboard_async: Some(Box::new(move |inbox| read_clipboard(inbox, clipboard_ctx.clone()))),
        print: Some(Spool::new(host.jobs_shared().clone())),
        intake: Some(intake),
        on_dirty: Some(Box::new(move |d| dirty.set(d))),
        store_font: Some(Box::new(font_store::store)),
        forget_font: Some(Box::new(font_store::forget)),
        load_system_fonts: Some(Box::new(move |preferred| {
            load_system_fonts(font_ctx.clone(), font_messages.clone(), preferred);
        })),
        ..Default::default()
    }
}

/// Most local fonts one Load System Installed Fonts installs (a designer's machine has thousands).
const MAX_SYSTEM_FONTS: usize = 500;
/// Most font bytes one Load System Installed Fonts reads into memory (wasm memory is small).
const MAX_SYSTEM_FONT_BYTES: usize = 256 << 20;

/// Most failed local fonts named (index and reason) in the one summary warning.
const MAX_SKIPPED_FONT_EXAMPLES: usize = 3;

/// Local fonts skipped because reading them failed: a count and a few examples, logged once.
#[derive(Default)]
struct SkippedFonts {
    count: usize,
    examples: Vec<String>,
}

impl SkippedFonts {
    fn record(&mut self, index: u32, reason: &str) {
        self.count += 1;
        if self.examples.len() < MAX_SKIPPED_FONT_EXAMPLES {
            self.examples.push(format!("local font {index}: {reason}"));
        }
    }

    fn warn(&self) {
        if self.count > 0 {
            log::warn!("local fonts: skipped {} that failed to load, e.g. {}", self.count, self.examples.join("; "));
        }
    }
}

/// Query the browser's Local Font Access API (`window.queryLocalFonts()`) and install the faces
/// into the global font database, up to [`MAX_SYSTEM_FONTS`] faces and [`MAX_SYSTEM_FONT_BYTES`].
fn load_system_fonts(ctx: egui::Context, messages: Rc<RefCell<Vec<String>>>, preferred: BTreeSet<String>) {
    wasm_bindgen_futures::spawn_local(async move {
        let Some(window) = web_sys::window() else {
            return;
        };
        let query_fn = match js_sys::Reflect::get(&window, &wasm_bindgen::JsValue::from_str("queryLocalFonts")) {
            Ok(val) if val.is_function() => js_sys::Function::from(val),
            _ => {
                messages.borrow_mut().push(wordcraft_ui_egui::i18n::t("Local font access is not supported by your browser.").to_string());
                ctx.request_repaint();
                return;
            }
        };
        let fonts_promise = match query_fn.call0(&window) {
            Ok(p) => js_sys::Promise::from(p),
            Err(_) => {
                log::warn!("queryLocalFonts call failed");
                messages.borrow_mut().push(wordcraft_ui_egui::i18n::t("Local font access was denied.").to_string());
                ctx.request_repaint();
                return;
            }
        };
        let fonts_val = match wasm_bindgen_futures::JsFuture::from(fonts_promise).await {
            Ok(val) => val,
            Err(_) => {
                log::warn!("queryLocalFonts promise rejected");
                messages.borrow_mut().push(wordcraft_ui_egui::i18n::t("Local font access was denied.").to_string());
                ctx.request_repaint();
                return;
            }
        };
        let font_list = js_sys::Array::from(&fonts_val);
        let family_property = wasm_bindgen::JsValue::from_str("family");
        let order = crate::font_order::prioritized_indices(font_list.length(), &preferred, |i| {
            js_sys::Reflect::get(&font_list.get(i), &family_property).ok().and_then(|family| family.as_string())
        });
        let mut loaded = 0usize;
        let mut total_bytes = 0usize;
        let mut skipped = SkippedFonts::default();
        // Fonts read but left out by a byte limit or refused by the font database (not duplicates).
        let mut left_out = 0usize;
        // Fonts looked at: a limit can stop the scan before the end of the list.
        let mut examined = 0u32;
        for i in order {
            if loaded >= MAX_SYSTEM_FONTS || total_bytes >= MAX_SYSTEM_FONT_BYTES {
                log::warn!("local fonts: stopped after {loaded} fonts ({total_bytes} bytes)");
                break;
            }
            examined += 1;
            let font_data = font_list.get(i);
            let blob_fn = match js_sys::Reflect::get(&font_data, &wasm_bindgen::JsValue::from_str("blob")) {
                Ok(f) => f,
                Err(_) => {
                    skipped.record(i, "blob accessor failed");
                    continue;
                }
            };
            if !blob_fn.is_function() {
                skipped.record(i, "blob is not a function");
                continue;
            }
            let blob_val = match js_sys::Function::from(blob_fn).call0(&font_data) {
                Ok(v) => v,
                Err(_) => {
                    skipped.record(i, "blob call failed");
                    continue;
                }
            };
            let blob_js = match wasm_bindgen_futures::JsFuture::from(js_sys::Promise::from(blob_val)).await {
                Ok(v) => v,
                Err(_) => {
                    skipped.record(i, "promise rejected");
                    continue;
                }
            };
            let blob = match blob_js.dyn_into::<web_sys::Blob>() {
                Ok(b) => b,
                Err(_) => {
                    skipped.record(i, "cast failed");
                    continue;
                }
            };
            // Skip a face too big on its own or for what is left of the budget, before reading it.
            let size = blob.size().clamp(0.0, usize::MAX as f64) as usize;
            if size > wordcraft_fonts::MAX_FONT_FILE_BYTES || total_bytes.saturating_add(size) > MAX_SYSTEM_FONT_BYTES {
                left_out += 1;
                continue;
            }
            let array_buffer = match wasm_bindgen_futures::JsFuture::from(blob.array_buffer()).await {
                Ok(b) => b,
                Err(_) => {
                    skipped.record(i, "read failed");
                    continue;
                }
            };
            let bytes = js_sys::Uint8Array::new(&array_buffer).to_vec();
            if bytes.len() > wordcraft_fonts::MAX_FONT_FILE_BYTES {
                left_out += 1;
                continue;
            }
            total_bytes = total_bytes.saturating_add(bytes.len());
            let ps_name = js_sys::Reflect::get(&font_data, &wasm_bindgen::JsValue::from_str("postscriptName"))
                .ok()
                .and_then(|v| v.as_string())
                .unwrap_or_else(|| format!("local-font-{i}"));
            let name = format!("{ps_name}.ttf");
            match wordcraft_fonts::FontDb::global().install_font(&name, &bytes) {
                Ok(_) => loaded += 1,
                Err(wordcraft_fonts::UserFontError::AlreadyAvailable(_)) => {}
                Err(e) => {
                    left_out += 1;
                    log::warn!("local font {name} skipped: {e}");
                }
            }
        }
        skipped.warn();
        // "Already available" only when the browser listed fonts and every one was looked at and was a duplicate.
        let msg = match local_font_status::local_font_status(font_list.length(), examined, loaded, skipped.count.saturating_add(left_out)) {
            local_font_status::LocalFontStatus::Loaded(count) => {
                wordcraft_ui_egui::i18n::fmt(wordcraft_ui_egui::i18n::t("Loaded {count} system fonts."), &[("count", &count.to_string())])
            }
            local_font_status::LocalFontStatus::NoneLoaded => {
                wordcraft_ui_egui::i18n::t("No system fonts were loaded; some failed or were skipped.").to_string()
            }
            local_font_status::LocalFontStatus::NoneFound => wordcraft_ui_egui::i18n::t("No system fonts were found.").to_string(),
            local_font_status::LocalFontStatus::AllAvailable => wordcraft_ui_egui::i18n::t("All system fonts are already available.").to_string(),
        };
        messages.borrow_mut().push(msg);
        ctx.request_repaint();
    });
}

/// Closing, reloading or leaving the tab with unsaved changes asks first. Browsers show their own
/// confirmation (a page can only ask for it), so there is no Save button: Cancel, then File › Save.
fn guard_unload(dirty: Rc<Cell<bool>>, files: Arc<BrowserFiles>) -> Result<(), String> {
    let window = web_sys::window().ok_or("no window")?;
    let on_unload = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(move |e: web_sys::BeforeUnloadEvent| {
        // A save still in the browser's picker hasn't written anything yet.
        if dirty.get() || files.pending_pick().is_some() {
            e.prevent_default();
            // Older browsers ask only when `returnValue` is set.
            e.set_return_value("unsaved changes");
        }
    });
    window.add_event_listener_with_callback("beforeunload", on_unload.as_ref().unchecked_ref()).map_err(|e| format!("{e:?}"))?;
    // The listener lives as long as the page.
    on_unload.forget();
    Ok(())
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// The `localStorage` key of the Normal template (#4237): the `Normal.dotx` bytes, base64.
const NORMAL_KEY: &str = "wordcraft.normal";

/// The Normal template in `localStorage` under [`NORMAL_KEY`], apart from the preferences so a
/// damaged or oversized template never costs them. `localStorage` writes a value whole.
struct NormalStore;

impl wordcraft_engine::normal_template::NormalStore for NormalStore {
    fn load(&self) -> Result<Option<Vec<u8>>, String> {
        let Some(store) = local_storage() else { return Ok(None) };
        let Some(text) = store.get_item(NORMAL_KEY).map_err(|e| format!("{e:?}"))? else { return Ok(None) };
        // Base64 is 4 bytes for every 3.
        if text.len() / 4 * 3 > wordcraft_engine::normal_template::MAX_TEMPLATE_BYTES {
            return Err("the stored Normal template is too large".into());
        }
        // Not base64 is damaged content, not an unreadable store: hand the raw text on so it fails to
        // parse and Set As Default replaces it (ADR 0002).
        Ok(Some(wordcraft_engine::cmd::insert::base64_decode(&text).unwrap_or_else(|| text.into_bytes())))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), String> {
        let store = local_storage().ok_or("browser storage is unavailable")?;
        store.set_item(NORMAL_KEY, &wordcraft_engine::cmd::insert::base64_encode(bytes)).map_err(|e| format!("browser storage refused it: {e:?}"))
    }

    fn reset(&self) -> Result<(), String> {
        let store = local_storage().ok_or("browser storage is unavailable")?;
        store.remove_item(NORMAL_KEY).map_err(|e| format!("{e:?}"))
    }
}
