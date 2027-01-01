// //// Neoffice — added file (no upstream equivalent): the browser's read of the system clipboard for the ribbon and menu Paste.

//! The ribbon and context-menu Paste in the browser.
//!
//! A desktop host reads the system clipboard at once ([`crate::system_clipboard`]); a browser only
//! reads it asynchronously, outside its paste events, and upstream's web build pastes the document's own copy
//! instead: text copied in another program never came in from the Paste button or the right-click
//! menu (only Ctrl+V, whose paste event carries the text, brought it). Here, a Paste, Keep Text
//! Only or Merge Formatting with no text asks the host to read the clipboard
//! ([`crate::Services::read_clipboard_async`]) and waits; when the read arrives, the same command
//! runs with its text and HTML, as Ctrl+V's would. With no text read, it runs as it did before (the
//! document's own copy, or "the clipboard is empty"); when the browser refused to read and nothing
//! was pasted, the status line says to paste with the keyboard, which the browser always allows.
//!
//! A Paste the framework asks the platform for is one more case. While the page or a field has the keyboard, the ribbon's
//! Paste button, its key tip and a field's own menu do not reach the app: the framework sends
//! [`egui::ViewportCommand::RequestPaste`], which eframe answers on the desktop alone: its web runner drops it, and the click
//! did nothing and said nothing. [`answer_request`] answers it at the end of the pass that asked: on the page the Paste above
//! runs, and for a text field (a search box, a dialog's) the browser is asked for its text, which [`take_field_paste`] puts
//! into a later frame's input as the paste event the desktop gives. To be taken out when eframe's web runner answers the
//! request.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use wordcraft_engine::cmd::paste::MAX_PASTE_BYTES;

use crate::WordApp;
use crate::system_clipboard::PASTE_EVENT_TEXT;

/// The system clipboard as the browser read it for the ribbon or a menu's Paste.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardRead {
    /// Its plain text, when it held some.
    pub text: Option<String>,
    /// The HTML flavour that came with the text, when there was one.
    pub html: Option<String>,
    /// The browser did not read it: the person said no, or the browser or the page does not allow it.
    pub refused: bool,
}

/// Where the host puts what the browser read.
pub type ClipboardInbox = Arc<Mutex<Option<ClipboardRead>>>;

/// A Paste waiting for the browser's read: where the read arrives, and the command to run then.
pub struct Pending {
    inbox: ClipboardInbox,
    id: String,
    params: Value,
}

/// Said when the browser did not read the clipboard and nothing was pasted.
pub const CLIPBOARD_REFUSED: &str = "Paste with Ctrl+V (⌘V on a Mac): the browser did not let the editor read the clipboard.";

/// The Paste commands that read the clipboard's text (Paste Special has its own dialog).
fn reads_the_clipboard(id: &str) -> bool {
    matches!(id, "edit.paste" | "edit.pasteText" | "edit.pasteMerge")
}

/// Whether the Paste says what it pastes, or the browser's paste event brought it (its text, under
/// [`PASTE_EVENT_TEXT`], or a picture offered to the clipboard for this frame): nothing to read then.
fn has_content(app: &WordApp, params: &Value) -> bool {
    ["text", "html", "rtf", "picture", PASTE_EVENT_TEXT].iter().any(|key| params.get(key).is_some())
        || crate::system_clipboard::handle(app).is_some_and(|clip| !clip.formats().is_empty())
}

/// Whether the key's Keep Text Only leaves the paste to the browser's own paste event: the browser sends one after
/// Ctrl+Shift+V, which the page takes while it has the keyboard, and pasting here too would paste twice.
pub(crate) fn left_to_the_event(app: &WordApp, ctx: &egui::Context, id: &str, params: &Value) -> bool {
    id == "edit.pasteText"
        && !has_content(app, params)
        && app.services.read_clipboard_async.is_some()
        && app.canvas.paste_event_follows_chord
        && app.canvas.focused(ctx)
}

/// The host calls this with each frame's raw events, once the commands of the frame before have run: it keeps the text of
/// the browser's paste event. The interface takes that event for the chord Ctrl+Shift+V (the press and the event are one
/// shortcut) and drops its text, which Keep Text Only then has nowhere else to find: a browser's clipboard cannot be read
/// at once, and a read of it would ask the person.
pub fn note_paste_event(app: &mut WordApp, events: &[egui::Event]) {
    app.paste_event_text = events.iter().rev().find_map(|event| match event {
        egui::Event::Paste(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    });
}

/// The key's Keep Text Only with the text of the paste event that came with it.
pub(crate) fn with_the_event_s_text(app: &mut WordApp, id: &str, mut params: Value) -> Value {
    if id == "edit.pasteText"
        && app.services.read_clipboard_async.is_some()
        && !has_content(app, &params)
        && let Some(text) = app.paste_event_text.take()
        && let Some(o) = params.as_object_mut()
    {
        o.insert("text".into(), Value::String(text.replace("\r\n", "\n")));
    }
    params
}

/// Start the browser's read for a Paste that has nothing to paste and a host that reads asynchronously only.
/// `Some` when the command now waits for the read (it runs from [`poll`]).
pub(crate) fn start(app: &mut WordApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if app.browser_paste_running || !reads_the_clipboard(id) || has_content(app, params) {
        return None;
    }
    let read = app.services.read_clipboard_async.as_ref()?;
    let inbox = ClipboardInbox::default();
    read(inbox.clone());
    app.browser_paste = Some(Pending { inbox, id: id.to_string(), params: params.clone() });
    Some(Ok(json!({"pending": "clipboard"})))
}

/// Whether the two texts are the same but for their line ends (Windows gives back `\r\n`).
fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// Run the Paste whose read has arrived, once, with the text and HTML read.
pub(crate) fn poll(app: &mut WordApp) {
    let Some(pending) = &app.browser_paste else { return };
    let Some(read) = pending.inbox.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let Some(Pending { id, mut params, .. }) = app.browser_paste.take() else { return };
    let text = read.text.filter(|t| !t.is_empty());
    let pasted_text = text.is_some();
    let own = app.session.clipboard.is_some() && text.as_deref().is_some_and(|t| same_text(t, &app.session.clipboard_text));
    if let (Some(text), Some(o)) = (text, params.as_object_mut()) {
        o.insert("text".into(), Value::String(text));
        // The system clipboard's, so not the document's own copy, unless the text is that copy's.
        o.insert("privateClipboard".into(), Value::Bool(own));
        if id != "edit.pasteText"
            && let Some(html) = read.html.filter(|h| !h.trim().is_empty() && h.len() <= MAX_PASTE_BYTES)
        {
            o.insert("html".into(), Value::String(html));
        }
    }
    app.browser_paste_running = true;
    let r = app.run(&id, params);
    app.browser_paste_running = false;
    if let Err(e) = r {
        let refused = read.refused && !pasted_text;
        app.status(if refused { tl!(CLIPBOARD_REFUSED).to_string() } else { e });
    }
}

/// A Paste a text field waits for: where the browser's read arrives, and the field.
pub struct FieldPaste {
    inbox: ClipboardInbox,
    field: egui::Id,
}

/// The end of a pass: answers the paste the framework asked the platform for in it, which a browser leaves unanswered.
/// It asks in the frame of the click, while it still counts as the person's gesture.
pub(crate) fn answer_request(app: &mut WordApp, ctx: &egui::Context) {
    let asked = || ctx.viewport(|viewport| viewport.commands.iter().any(|command| matches!(command, egui::ViewportCommand::RequestPaste)));
    let Some(read) = app.services.read_clipboard_async.as_ref() else { return };
    if !asked() {
        return;
    }
    let field = craft::ui::runtime::focus::focused_rec(ctx).filter(|record| record.stop.text && !app.canvas.focused(ctx));
    let Some(field) = field.map(|record| record.stop.id) else {
        if let Err(error) = app.run("edit.paste", json!({})) {
            log::debug!("paste: {error}");
        }
        return;
    };
    let inbox = ClipboardInbox::default();
    read(inbox.clone());
    app.field_paste = Some(FieldPaste { inbox, field });
}

/// Each frame's raw events, before the frame: what the browser read for a text field comes in as its paste event. It is
/// dropped when the person pasted with the keys meanwhile, or went to another field.
pub fn take_field_paste(app: &mut WordApp, ctx: &egui::Context, events: &mut Vec<egui::Event>) {
    if events.iter().any(|event| matches!(event, egui::Event::Paste(_))) {
        app.field_paste = None;
    }
    let Some(waiting) = &app.field_paste else { return };
    let Some(read) = waiting.inbox.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let Some(FieldPaste { field, .. }) = app.field_paste.take() else { return };
    if craft::ui::runtime::focus::focused_rec(ctx).is_none_or(|record| record.stop.id != field) {
        return;
    }
    match read.text.filter(|text| !text.is_empty()) {
        Some(text) => events.push(egui::Event::Paste(text.replace("\r\n", "\n"))),
        None if read.refused => app.status(tl!(CLIPBOARD_REFUSED).to_string()),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{By, Queryable as _};
    use serde_json::json;
    use wordcraft_engine::Session;

    use super::*;
    use crate::Services;

    type Reads = Rc<RefCell<Vec<ClipboardInbox>>>;

    /// An app whose browser clipboard hands each read's inbox to the test.
    fn app() -> (WordApp, Reads) {
        let reads: Reads = Rc::new(RefCell::new(Vec::new()));
        let started = reads.clone();
        let services = Services { read_clipboard_async: Some(Box::new(move |inbox| started.borrow_mut().push(inbox))), ..Default::default() };
        (WordApp::new(Session::new(wordcraft_doc::Document::new()), services), reads)
    }

    fn answer(reads: &Reads, read: ClipboardRead) {
        let inbox = reads.borrow().last().cloned().unwrap();
        *inbox.lock().unwrap() = Some(read);
    }

    fn first_para(a: &WordApp) -> String {
        let focus = a.session.sel.focus.clone();
        a.session.doc.para_at(&focus).map(|p| p.text.clone()).unwrap_or_default()
    }

    fn bold_at(a: &WordApp, off: usize) -> bool {
        let focus = a.session.sel.focus.clone();
        a.session.doc.para_at(&focus).and_then(|p| p.props_of_char(off).bold).unwrap_or(false)
    }

    #[test]
    fn the_ribbon_paste_pastes_the_text_copied_in_another_program() {
        let (mut a, reads) = app();
        assert_eq!(a.run("edit.paste", json!({})).unwrap(), json!({"pending": "clipboard"}));
        assert_eq!(reads.borrow().len(), 1, "one read per Paste");
        assert_eq!(first_para(&a), "", "nothing is pasted before the browser answers");
        answer(&reads, ClipboardRead { text: Some("from elsewhere".into()), ..Default::default() });
        poll(&mut a);
        assert_eq!(first_para(&a), "from elsewhere");
        // Pasted once.
        poll(&mut a);
        assert_eq!(first_para(&a), "from elsewhere");
        assert_eq!(reads.borrow().len(), 1);
    }

    #[test]
    fn the_html_read_with_the_text_keeps_its_formatting_and_keep_text_only_drops_it() {
        let (mut a, reads) = app();
        let read = ClipboardRead { text: Some("plain strong".into()), html: Some("<p>plain <b>strong</b></p>".into()), refused: false };
        a.run("edit.paste", json!({})).unwrap();
        answer(&reads, read.clone());
        poll(&mut a);
        assert_eq!(first_para(&a), "plain strong");
        assert!(!bold_at(&a, 0) && bold_at(&a, 7));
        a.run("edit.undo", json!({})).unwrap();
        a.run("edit.pasteText", json!({})).unwrap();
        answer(&reads, read);
        poll(&mut a);
        assert_eq!(first_para(&a), "plain strong");
        assert!(!bold_at(&a, 7));
    }

    #[test]
    fn a_refused_read_with_nothing_to_paste_says_to_use_the_keyboard() {
        let (mut a, reads) = app();
        a.run("edit.paste", json!({})).unwrap();
        answer(&reads, ClipboardRead { refused: true, ..Default::default() });
        poll(&mut a);
        assert_eq!(a.status.as_ref().map(|s| s.text.as_str()), Some(CLIPBOARD_REFUSED));
        assert_eq!(reads.borrow().len(), 1, "the Paste run after the read never asks again");
    }

    #[test]
    fn a_paste_that_brings_its_content_never_reads_the_clipboard() {
        let (mut a, reads) = app();
        a.run("edit.paste", json!({"text": "explicit"})).unwrap();
        a.run("edit.paste", json!({PASTE_EVENT_TEXT: " event"})).unwrap();
        assert!(reads.borrow().is_empty());
        assert_eq!(first_para(&a), "explicit event");
    }

    type Shown = egui_kittest::Harness<'static, WordApp>;

    /// The app drawn as the browser draws it: nothing answers a paste request of the framework.
    fn shown(app: WordApp) -> Shown {
        let mut h = crate::test_harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
        crate::test_harness::frames(&mut h, 6);
        h
    }

    /// The button's click reached no one in a browser: the framework asked it for a paste event.
    #[test]
    fn the_ribbon_s_paste_button_pastes_while_the_page_has_the_keyboard() {
        let (a, reads) = app();
        let mut h = shown(a);
        let ctx = h.ctx.clone();
        h.state_mut().canvas.focus_page(&ctx);
        crate::test_harness::frames(&mut h, 2);
        assert!(h.state().canvas.focused(&ctx), "the page has the keyboard");
        h.query_all(By::new().role(Role::Button).label(tl!("Paste"))).next().unwrap().click();
        crate::test_harness::frames(&mut h, 3);
        assert_eq!(reads.borrow().len(), 1, "one click, one read");
        answer(&reads, ClipboardRead { text: Some("from elsewhere".into()), ..Default::default() });
        crate::test_harness::frames(&mut h, 3);
        assert_eq!(first_para(h.state()), "from elsewhere");
        assert_eq!(reads.borrow().len(), 1);
    }

    /// A search box whose own menu's Paste was clicked.
    fn search_box_asked() -> (Shown, Reads) {
        let (a, reads) = app();
        let mut h = shown(a);
        h.state_mut().run("edit.find", json!({})).unwrap();
        crate::test_harness::frames(&mut h, 4);
        h.query_all_by_role(Role::TextInput).find(|node| node.is_focused()).unwrap().click_secondary();
        crate::test_harness::frames(&mut h, 4);
        h.query_all(By::new().role(Role::MenuItem).label_contains(tl!("Paste"))).next().unwrap().click();
        crate::test_harness::frames(&mut h, 3);
        assert_eq!(reads.borrow().len(), 1, "the browser is asked once");
        (h, reads)
    }

    /// What the host does with a frame's events ([`take_field_paste`]), then the frame.
    fn next_frame(h: &mut Shown, mut events: Vec<egui::Event>) -> Vec<String> {
        let ctx = h.ctx.clone();
        take_field_paste(h.state_mut(), &ctx, &mut events);
        let pasted = events.iter().filter_map(|e| if let egui::Event::Paste(text) = e { Some(text.clone()) } else { None }).collect();
        for event in events {
            h.event(event);
        }
        crate::test_harness::frames(h, 2);
        pasted
    }

    #[test]
    fn a_field_s_paste_gets_the_text_the_browser_read() {
        let (mut h, reads) = search_box_asked();
        assert!(next_frame(&mut h, Vec::new()).is_empty(), "nothing before the browser answers");
        answer(&reads, ClipboardRead { text: Some("two\r\nlines".into()), ..Default::default() });
        assert_eq!(next_frame(&mut h, Vec::new()), ["two\nlines"]);
        assert!(next_frame(&mut h, Vec::new()).is_empty(), "once");
        assert_eq!(first_para(h.state()), "", "the page takes nothing of it");
    }

    #[test]
    fn a_field_s_paste_is_dropped_when_the_keys_pasted_meanwhile_or_the_field_was_left() {
        let (mut h, reads) = search_box_asked();
        assert_eq!(next_frame(&mut h, vec![egui::Event::Paste("by the keys".into())]), ["by the keys"]);
        answer(&reads, ClipboardRead { text: Some("late".into()), ..Default::default() });
        assert!(next_frame(&mut h, Vec::new()).is_empty(), "the keys' paste was the paste");

        let (mut h, reads) = search_box_asked();
        let ctx = h.ctx.clone();
        h.state_mut().canvas.focus_page(&ctx);
        crate::test_harness::frames(&mut h, 2);
        answer(&reads, ClipboardRead { text: Some("late".into()), ..Default::default() });
        assert!(next_frame(&mut h, Vec::new()).is_empty(), "the field was left");
        assert_eq!(first_para(h.state()), "");
    }

    #[test]
    fn a_field_s_refused_read_says_to_use_the_keyboard() {
        let (mut h, reads) = search_box_asked();
        answer(&reads, ClipboardRead { refused: true, ..Default::default() });
        assert!(next_frame(&mut h, Vec::new()).is_empty());
        assert_eq!(h.state().status.as_ref().map(|s| s.text.as_str()), Some(CLIPBOARD_REFUSED));
    }
}
