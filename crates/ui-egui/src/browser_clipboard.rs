// //// Neoffice — added file (no upstream equivalent): the browser's read of the system clipboard for the ribbon and menu Paste.

//! The ribbon and context-menu Paste in the browser.
//!
//! A desktop host reads the system clipboard at once ([`crate::Services::clipboard_text`]); a
//! browser only reads it asynchronously, and upstream's web build pastes the document's own copy
//! instead: text copied in another program never came in from the Paste button or the right-click
//! menu (only Ctrl+V, whose paste event carries the text, brought it). Here, a Paste, Keep Text
//! Only or Merge Formatting with no text asks the host to read the clipboard
//! ([`crate::Services::read_clipboard_async`]) and waits; when the read arrives, the same command
//! runs with its text and HTML, as Ctrl+V's would. With no text read, it runs as it did before (the
//! document's own copy, or "the clipboard is empty"); when the browser refused to read and nothing
//! was pasted, the status line says to paste with the keyboard, which the browser always allows.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{Value, json};
use wordcraft_engine::cmd::paste::MAX_PASTE_BYTES;

use crate::WordApp;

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

/// Start the browser's read for a Paste that has no text and a host that reads asynchronously only.
/// `Some` when the command now waits for the read (it runs from [`poll`]).
pub(crate) fn start(app: &mut WordApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    if app.browser_paste_running || app.services.clipboard_text.is_some() || !reads_the_clipboard(id) || params.get("text").is_some() {
        return None;
    }
    let read = app.services.read_clipboard_async.as_ref()?;
    let inbox = ClipboardInbox::default();
    read(inbox.clone());
    app.browser_paste = Some(Pending { inbox, id: id.to_string(), params: params.clone() });
    Some(Ok(json!({"pending": "clipboard"})))
}

/// Run the Paste whose read has arrived, once, with the text and HTML read.
pub(crate) fn poll(app: &mut WordApp) {
    let Some(pending) = &app.browser_paste else { return };
    let Some(read) = pending.inbox.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let Some(Pending { id, mut params, .. }) = app.browser_paste.take() else { return };
    let text = read.text.filter(|t| !t.is_empty());
    let pasted_text = text.is_some();
    if let (Some(text), Some(o)) = (text, params.as_object_mut()) {
        o.insert("text".into(), Value::String(text));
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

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
        assert_eq!(a.status_msg.as_ref().map(|(m, _)| m.as_str()), Some(CLIPBOARD_REFUSED));
        assert_eq!(reads.borrow().len(), 1, "the Paste run after the read never asks again");
    }

    #[test]
    fn a_host_that_reads_the_clipboard_at_once_never_waits_for_the_browser() {
        let (mut a, reads) = app();
        a.services.clipboard_text = Some(Box::new(|| Some("now".into())));
        a.run("edit.paste", json!({})).unwrap();
        assert!(reads.borrow().is_empty());
        assert_eq!(first_para(&a), "now");
    }
}
