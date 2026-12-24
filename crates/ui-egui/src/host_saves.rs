// //// Neoffice — added file (no upstream equivalent): the saves a hosting page stores, and its answers to them.

//! A page that frames the browser build (`?host=parent`: the Drive of the Suite, Neodesk's window) is handed every
//! file the editor would download (`wordcraft:save`) and answers how storing it went (`wordcraft:saved {name, ok,
//! error}`, Neoffice's addition to upstream's bridge contract, `apps/wordcraft-web/src/web/host.rs`).
//!
//! Each save the page is handed finishes later, as one in the browser's save picker does: the app holds its ticket (a
//! [`PickId`], `WordApp::saves_in_flight`) and the page's answer ends it ([`HostSaves::take`], which the web shell's
//! `Files` hands the app). A refusal then takes upstream's own path (`WordApp::settle_saves`): the document it was for is
//! unsaved again and the status bar says why; and while the page has not answered, the save is not confirmed (the
//! leave-page guard warns, New and Open would ask first).
//!
//! The page has one answer a picker has not: after refusing a save (someone else saved the file since it was
//! opened), it may store those same bytes once the person has settled it there (replacing the other version, or
//! keeping a copy) and say `ok: true` again, with no save of that name still waiting. That marks the document saved
//! again, if it has not changed since that file was handed over ([`HostSaves::settle`]).
//!
//! A page that never answers leaves its saves unconfirmed: the leave-page guard keeps warning. The Drive of the Suite
//! and Neodesk answer every save, in the order they were made.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use craft::host::{PickId, Picked};

use crate::WordApp;

/// The saves handed to the hosting page and its answers, shared by the bridge, the shell's `Files` and the shell (a cheap clone).
#[derive(Clone, Default)]
pub struct HostSaves(Arc<Mutex<State>>);

/// A save handed to the page and not answered.
struct Waiting {
    ticket: PickId,
    name: String,
    /// The document becomes the file of that name (Save As, or the first save).
    save_as: bool,
}

#[derive(Default)]
struct State {
    /// Saves handed to the page and not answered, oldest first.
    waiting: VecDeque<Waiting>,
    /// The page's answers the app has not taken yet.
    answers: HashMap<PickId, Picked>,
    /// Files handed over since the shell last settled (name, `save_as`): it notes the document's revision for them then.
    handed: Vec<(String, bool)>,
    /// For each file name that, stored, saves the document (not an export): (revision, document id) of the document
    /// when it was last handed over under that name, and its `save_as`.
    handed_rev: HashMap<String, ((u64, u64), bool)>,
    /// Names the page said it stored when no save of them was waiting (a refused save the person then settled).
    confirmed: Vec<String>,
}

impl HostSaves {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `name` was handed to the page as the save `ticket`: it finishes when the page answers.
    pub fn handed(&self, ticket: PickId, name: &str, save_as: bool) {
        let mut state = self.state();
        state.waiting.push_back(Waiting { ticket, name: name.to_string(), save_as });
        state.handed.push((name.to_string(), save_as));
    }

    /// The save `ticket` could not be handed to the page: it has failed.
    pub fn failed(&self, ticket: PickId, error: String) {
        self.state().answers.insert(ticket, Picked::Failed(error));
    }

    /// The page's answer for `name`: `Ok` when it stored it, the reason otherwise. It ends the oldest save of that name
    /// still waiting (an answer that names no file ends the oldest save). With none waiting, a stored file is the late
    /// answer of a save it refused before (see [`Self::settle`]), and a refusal is only logged: the save it was for
    /// has already ended.
    pub fn answered(&self, name: &str, result: Result<(), String>) {
        let mut state = self.state();
        let at = if name.is_empty() { (!state.waiting.is_empty()).then_some(0) } else { state.waiting.iter().position(|w| w.name == name) };
        match (at.and_then(|at| state.waiting.remove(at)), result) {
            (Some(save), Ok(())) => {
                // A Save As or a first save makes the document that file, so the answer names it; an overwrite of the
                // opened file, or a copy, leaves the document's file as it is.
                let picked =
                    if save.save_as { Picked::Saved { path: PathBuf::from(&save.name), file_type: None } } else { Picked::Downloaded(save.name) };
                state.answers.insert(save.ticket, picked);
            }
            (Some(save), Err(error)) => {
                state.answers.insert(save.ticket, Picked::Failed(error));
            }
            (None, Ok(())) => state.confirmed.push(name.to_string()),
            (None, Err(error)) => log::warn!("the hosting page refused {name}, which it had already answered for: {error}"),
        }
    }

    /// How the save `ticket` ended, once.
    pub fn take(&self, ticket: PickId) -> Option<Picked> {
        self.state().answers.remove(&ticket)
    }

    /// The app no longer waits for `ticket`; whether it was a save of the page's. The page still answers it, and that
    /// answer must not be another save's.
    pub fn forget(&self, ticket: PickId) -> bool {
        let mut state = self.state();
        state.answers.remove(&ticket).is_some() || state.waiting.iter().any(|w| w.ticket == ticket)
    }

    /// Saves handed to the page that it has not answered yet.
    pub fn waiting(&self) -> usize {
        self.state().waiting.len()
    }

    /// Called by the shell every frame, before the app's own pass: notes the revision of the document for a file just
    /// handed over that saves it, and marks the document saved again when the page stored a save of it that it had
    /// refused, if the document is still the one handed over under that name and has not changed since (a later edit
    /// is not in those bytes; an export handed over meanwhile changes nothing). The refusal's message goes with it.
    pub fn settle(&self, app: &mut WordApp) {
        let now = (app.session.rev(), app.session.document_id());
        let mut state = self.state();
        for (name, save_as) in std::mem::take(&mut state.handed) {
            if saves_the_document(app, &name) {
                state.handed_rev.insert(name, (now, save_as));
            }
        }
        for name in std::mem::take(&mut state.confirmed) {
            let Some(&(handed, save_as)) = state.handed_rev.get(&name) else { continue };
            if handed == now && saves_the_document(app, &name) {
                app.session.dirty = false;
                if save_as {
                    app.session.path = Some(PathBuf::from(&name));
                }
                if app.status.as_ref().is_some_and(|status| status.text.contains(name.as_str())) {
                    app.status = None;
                }
            }
        }
    }
}

/// Whether a file of this name, stored, saves the document (as `WordApp::execute` marks it saved): a format that keeps
/// everything, or the text file a hosting page opened, saved under its own name.
fn saves_the_document(app: &WordApp, name: &str) -> bool {
    crate::keeps_everything(name) || app.is_text_saved_in_place(name)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wordcraft_engine::Session;

    use super::*;
    use crate::Services;
    use crate::test_harness::HostPage;

    /// An editor hosted by a page that takes its saves, as the web shell connects it, with "Unsaved words" typed.
    fn hosted() -> (WordApp, HostSaves) {
        let page = HostPage::default();
        let services = Services { host_owns_documents: true, ..Default::default() };
        let mut app = WordApp::new(Session::new(wordcraft_doc::Document::new()), services).with_host(page.host());
        app.run("text.insert", json!({"text": "Unsaved words"})).unwrap();
        assert!(app.session.dirty);
        (app, page.saves)
    }

    fn status(app: &WordApp) -> String {
        app.status.as_ref().map(|s| s.text.clone()).unwrap_or_default()
    }

    #[test]
    fn a_save_the_page_stores_ends_and_leaves_the_document_saved() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        assert!(!app.session.dirty, "handed over, the document looks saved");
        assert_eq!((app.saves_in_flight.len(), host.waiting()), (1, 1), "until the page answers, the save is not confirmed");
        host.answered("letter.docx", Ok(()));
        app.settle_saves();
        assert_eq!((app.saves_in_flight.len(), host.waiting()), (0, 0));
        assert!(!app.session.dirty);
    }

    #[test]
    fn a_save_the_page_refuses_leaves_the_document_unsaved_and_says_why() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        app.status = None;
        host.answered("letter.docx", Err("Someone else changed this document since you opened it.".into()));
        app.settle_saves();
        assert_eq!(app.saves_in_flight.len(), 0);
        assert!(app.session.dirty, "the document is unsaved again");
        let said = status(&app);
        assert!(said.contains("Couldn't save letter.docx") && said.contains("Someone else changed"), "{said:?}");
        assert!(!said.contains("download"), "nothing was downloaded: {said:?}");
    }

    #[test]
    fn a_refused_save_the_page_stores_later_is_saved_again_unless_the_document_changed() {
        for edit_after in [false, true] {
            let (mut app, host) = hosted();
            app.run("file.save", json!({"path": "letter.docx"})).unwrap();
            host.settle(&mut app);
            host.answered("letter.docx", Err("conflict".into()));
            app.settle_saves();
            assert!(app.session.dirty);
            if edit_after {
                app.run("text.insert", json!({"text": " and more"})).unwrap();
            }
            // The person replaces the other version on the page: those bytes are stored now.
            host.answered("letter.docx", Ok(()));
            host.settle(&mut app);
            assert_eq!(app.session.dirty, edit_after, "edited after the save: {edit_after}");
        }
    }

    #[test]
    fn an_export_handed_over_after_a_refused_save_does_not_make_its_late_answer_save_a_later_edit() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        host.settle(&mut app);
        host.answered("letter.docx", Err("conflict".into()));
        app.settle_saves();
        app.run("text.insert", json!({"text": " and more"})).unwrap();
        app.run("file.exportPdf", json!({"path": "letter.pdf"})).unwrap();
        host.settle(&mut app);
        host.answered("letter.pdf", Ok(()));
        app.settle_saves();
        // The page stores the refused bytes of letter.docx, which don't have the later edit.
        host.answered("letter.docx", Ok(()));
        host.settle(&mut app);
        assert!(app.session.dirty, "the edit made after the refused save is still unsaved");
    }

    #[test]
    fn an_answer_that_names_no_file_ends_the_oldest_save() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        host.answered("", Err("refused".into()));
        app.settle_saves();
        assert_eq!((app.saves_in_flight.len(), host.waiting()), (0, 0));
        assert!(app.session.dirty);
    }

    #[test]
    fn each_answer_ends_the_save_of_its_own_name() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        app.run("file.exportPdf", json!({"path": "letter.pdf"})).unwrap();
        assert_eq!(app.saves_in_flight.len(), 2);
        // The export's answer first: it doesn't end the document's save.
        host.answered("letter.pdf", Ok(()));
        app.settle_saves();
        assert_eq!((app.saves_in_flight.len(), host.waiting()), (1, 1));
        assert!(!app.session.dirty);
        host.answered("letter.docx", Err("the disk is full".into()));
        app.settle_saves();
        assert_eq!(app.saves_in_flight.len(), 0);
        assert!(app.session.dirty, "the document's own save was refused");
    }

    #[test]
    fn a_refusal_with_no_save_waiting_changes_nothing() {
        let (mut app, host) = hosted();
        app.run("file.save", json!({"path": "letter.docx"})).unwrap();
        host.answered("letter.docx", Ok(()));
        app.settle_saves();
        host.answered("letter.docx", Err("late".into()));
        host.settle(&mut app);
        app.settle_saves();
        assert!(!app.session.dirty);
    }
}
