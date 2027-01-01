# Neoffice fork markers

Map of **our** divergence from upstream (`storytold/wordcraft`) in this fork (`bvisible/wordcraft`, branch
`version-15`). Everything that can carry a comment carries a `//// Neoffice — …` marker in place:
`// //// Neoffice — …` in Rust (a bare `////` is an error for clippy), `# //// Neoffice — …` in TOML
and YAML, `<!-- //// Neoffice — … -->` in Markdown. This file holds the base of the divergence and
what cannot carry a comment.

At the next upstream merge, `grep -rn "////"` in the source plus this file give the complete
picture of what is ours and why.

- **Upstream**: `storytold/wordcraft`, branch `main`.
- **Base of the divergence**: `e059dd7ec2d5477a367195d7789ad085a39a8368`, the tag `v0.22.0`, merged on 2026-12-24 (before: `5d658dc033f3139926839bffd6ae0eef558c210c`,
  the tag `v0.19.1`, merged on 2026-12-01; `079f478bd85df7bcc567e3bafa7d7219096f9c3c`,
  the tag `v0.18.1`, merged on 2026-11-12; `5cd53f184aab11def13b7fced18727159b9bc96a`, the tag `v0.14.0`, merged on 2026-11-02;
  `9130181`, the tag `v0.10.0`, merged on 2026-10-23, and `a9afeb4`, upstream's `main` of 2026-10-14; `version-15` was cut at the tag `v0.6.1`,
  `7dfa6b0`, on 2026-10-13). Move it at each upstream merge. The check works it out itself (the common ancestor with
  upstream's `main`), so this line is for the reader.

## What the fork adds

Three workflow files and one feature, all marked in place. The workflow files are new files that carry
their own `//// Neoffice — added file` header.

- `.github/workflows/neoffice-web.yml`: builds the browser version on a GitHub runner, started by
  hand, with the packaging script upstream's own release job runs. Upstream's workflows are
  disabled on this fork, because they need upstream's signing secrets.
- `.github/workflows/neoffice-markers.yml`: fails a push to `version-15` when a change to
  upstream's code since the common ancestor carries no marker.
- `.github/workflows/neoffice-ci.yml`: runs upstream's own quality gate, `cargo xtask ci`, on a
  GitHub runner (by hand, or on a push that touches code), because the maintainer's Mac has too
  little disk to run it for every change. It checks out `craft-fonts` at the commit upstream's own gate
  (`ci.yml`) and release use, as that gate does, and, since v0.14.0, `craft-i18n` at the commit of `craft-i18n.rev`
  (the interface translations left the repository: without that checkout the interface is English only);
  `neoffice-web.yml` does the same, and fails when French, German, Spanish and Italian are not in the wasm. Upstream's
  `ci.yml`, `nix.yml` and `sonarcloud.yml` are disabled on this fork, like its other workflows.
- **The Nora assistant pane** (Neoffice's assistant, in a pane at the right of the page), off until
  File › Options › Advanced › Assistant or the `ui.nora` command turns it on. It is built on
  `craft-nora` (the conversation with Nora, no I/O) and `craft-nora-ui` (the egui panel), two crates
  of Neoffice's `craft-libs` fork that depend on egui only. New file
  `crates/ui-egui/src/nora_pane.rs`; marked changes in `Cargo.toml` and `crates/ui-egui/Cargo.toml`
  (the two dependencies), `crates/ui-egui/src/lib.rs` (the `nora_pane` preference, the pane's
  state), `crates/ui-egui/src/app/commands.rs` (the `ui.nora` command), `crates/ui-egui/src/services.rs`
  (`Services::nora_http` and `Services::nora_inbox` for the host's connection), `crates/ui-egui/src/panes/host.rs`
  (the pane's panel, outermost at the right) and `crates/ui-egui/src/options.rs` (the checkbox). Without a host connection, which is every build today, the pane says that Nora isn't
  available and offers no text box. With one, what Nora asks for in the document is played through
  `WordApp::execute`, editing commands only (`refusal` in `nora_pane.rs`): not those that open, save,
  close or replace a document (the mail merge's included, and a comparison shown in a new document),
  nor those that are the person's (the
  interface, the View tab and the view settings and panes of other tabs, their undo history and
  Repeat, their clipboard (Replace with `^c` included) and the format painter, their searches (a search
  names its text; the person's Find is put back after each command), Read Aloud, the tools for their next clicks and their
  pens, macros, their settings, dictionary and fonts), nor one with a parameter that names a file (as
  text: `path` is also a place in the document) or holds a password, at any depth. A command that asks
  the interface for a dialog, a file picker or a pane's search box is refused: while the pane plays a
  command, `WordApp::after_command` hands such requests to the pane instead of acting on them (a
  marked line in `crates/ui-egui/src/app/commands.rs`). Nora's commands also run with automation roots that
  grant no file at all (`AutomationRoots::none`, upstream's since v0.22.0; our test of it stays in
  `crates/engine/src/file_access.rs`). An action that fails puts back the document, its undo history and the person's view as they
  were. The pane's Undo takes back Nora's last change only while the document is still at the revision
  that change left (`Session::rev`), so it never takes back the person's own work, also after they
  undid Nora's change and typed; an action that changed nothing answers with `"changed": false` and
  leaves nothing for the pane's Undo (craft-nora offers no Undo for it either, from `9d28340` on;
  `Cargo.toml` pins `9b86b0e` (26.12.2026, the panel's Undo) after `c85df71`, the fork's merge of the craft-libs revision upstream's v0.22.0 pins, `c09cc994`; its Nora crates are those of `8fe8f1f`). While Nora works the panel's Send button is a Stop button, and a failure of
  the connection to Nora is said in the interface language (`error_words`, French in `i18n/neoffice.rs`). At the undo limit (500 steps) the pane counts Nora's steps with
  upstream's `Session::undo_mark` (v0.10.0; ours, `undo_pushed`, gave the same count and is gone) and rolls a
  failed action back with `Session::edit_snapshot_whole`, added in `crates/engine/src/session/snapshot.rs` (marked):
  `undo_depth` stops growing there, and `edit_snapshot` keeps only the oldest four steps. The Spike
  (`edit.spike`, `edit.insertSpike`, v0.10.0) and Load System Installed Fonts are the person's, refused like
  the clipboard and the fonts they added; so is Set Proofing Language with `default: true`, which also saves the
  language for the person's future documents (the language of the text itself stays Nora's).
  Her strings are translated outside upstream's catalogs, in the new file
  `crates/ui-egui/src/i18n/neoffice.rs` (French), which `i18n::tr` falls back to (marked lines in
  `crates/ui-egui/src/i18n.rs`). It refuses the commands that open, create, close or switch to another document or
  open another window (`switches_document`, `crates/ui-egui/src/host_guard.rs`), which now includes
  `file.closeDocument`, `view.switchWindows`, `view.newWindow` and `mailings.printDocuments` (v0.14.0 keeps several
  documents open).
  The browser build connects the pane with a `fetch` made with the hosting page's own session
  (new file `apps/wordcraft-web/src/web/nora.rs`; marked changes in `apps/wordcraft-web/src/web.rs`
  and the web-sys features of `apps/wordcraft-web/Cargo.toml`, and a re-export in
  `crates/ui-egui/src/lib.rs`, the types in `services.rs`): a page that asks for it with `?nora` gets the pane open and connected
  to the page's own origin; every other page behaves exactly as before. `?nora=<origin>` is taken only
  when it is the page's own origin, or a loopback origin from a loopback page (the workshop's stand-in
  server); any other origin the address names is refused with a console warning, and only the hosting
  page can name another one (`window.wordcraftNora.origin`). The CSRF token and the headers of
  `window.wordcraftNora` go only with calls to the page's own origin. The rules are in the new file
  `apps/wordcraft-web/src/nora_origin.rs`, tested natively; before, a link to an editor with
  `?nora=https://elsewhere.example` sent the person's messages, what Nora read of the document and the
  page's CSRF token there.
- **The Nora pane redone, 2026-11-05** (`craft-nora-ui` at `7bc770d`: the Neoffice design system's look, Nora's sphere, what she is
  doing in words, and a microphone). The panel now draws its own canvas, head and close button, so `crates/ui-egui/src/panes/host.rs`
  gives it a frame with no fill and no margin and drops the old title row (`nora_header`), and `crates/ui-egui/src/nora_pane.rs` no
  longer passes the editor's colours (`style` is gone). Dictation is offered only where the host says it carries a recording to the
  server: `Services::nora_dictation` (`crates/ui-egui/src/services.rs`), set from `window.wordcraftNoraDictation` on the page or the
  page that frames the editor (`apps/wordcraft-web/src/web/nora.rs`, `host_flag`). While the window is hidden eframe runs
  no frame, only `logic`: `WordApp::logic` (`crates/ui-egui/src/app.rs`) calls `nora_pane::pump_hidden`, so that Nora's queue is
  read and her actions played (`drive` reads the page's clock). New French strings in `crates/ui-egui/src/i18n/neoffice.rs`.
- **The URL flags of the browser build read by name** (new file `apps/wordcraft-web/src/flags.rs`,
  `URLSearchParams`; marked lines in `apps/wordcraft-web/src/web.rs` and `apps/wordcraft-web/src/main.rs`,
  which builds the two new modules for the native tests too): upstream found `webgl` and `sample`
  anywhere in the query, so `?author=webgl-fan` forced WebGL2 and `?nora=https://sample.example` opened
  the sample document.
- **The host bridge of the browser build**: since v0.11.0 upstream ships the bridge itself
  (`apps/wordcraft-web/src/host.rs`, `?host=parent`, same origin: `wordcraft:ready`, `wordcraft:open`,
  `wordcraft:save` with its `saveAs`, `wordcraft:dirty`, `wordcraft:failed`, and `?author=`), the contract one host page (the
  Drive of the Suite, NeoDesk's window) uses to drive every Craft editor. **Since v0.18.0 upstream's bridge is `craft-web-host`'s**
  (storytold/craft-libs: the same messages for every Craft app, and a second mode, `data-host="page"`, DOM `CustomEvent`s on the
  canvas, for a page that runs the editor in its own document): **we keep our own `host.rs`** (decision of 2026-11-12: its guarantees
  are ours, `wordcraft:saved` above all, a save that is refused must never look saved), so `Bridge::detect(&canvas)` is not used, a
  canvas with `data-host="page"` is not a hosted editor here, and the `web-host` feature of `craft` stays in
  `apps/wordcraft-web/Cargo.toml` as upstream has it, unused by our code. **No page command API in a hosted editor**: upstream's `window.wordcraft` (`apps/wordcraft-web/src/api.rs`,
  `craft-web-api`: `execute`, `commands`, `docInspect`, `uiInspect`, `screenshot`) is a control channel any script of the page can
  call; `apps/wordcraft-web/src/api_policy.rs` (new file, tested natively, and a test reads `web.rs` to prove the install goes through
  it) installs it only in an editor no page hosts. Ours is what the upstream bridge lacks, marked in that file
  (our own `apps/wordcraft-web/src/web/host.rs` is gone): `wordcraft:saved` (`ok: false` marks the
  document unsaved again and says why, a later `ok: true` marks it saved again when it has not changed since it was
  handed over: upstream's bridges have no answer to a save), the page's `id` for the file it opens, the page's files in an
  inbox of their own, and the flags below it sets on `Services`. Marked changes in `apps/wordcraft-web/src/web.rs` (the
  shell settles the answers; the name and initials stored on an earlier visit do not sign a hosted visit, and stay what
  the browser stores) and the web-sys features of `apps/wordcraft-web/Cargo.toml`. Since v0.10.0 each
  save handed over is a save that finishes later on upstream's tickets (`async_saves`, #1315), as one in the
  browser's save picker is: the new file `crates/ui-egui/src/host_saves.rs` starts the ticket (from upstream's
  `Files` service, which the bridge wraps (`HostedFiles`), and `Services::async_saves` stays the app's, where
  upstream's bridge clears it) and ends it with the page's answer, and a refusal takes upstream's own path
  (`settle_async_saves`, one marked line for "Couldn't save" instead of "Couldn't download"). The Nora pane's state is
  applied after the preferences upstream's browser build keeps (`prefs.rs`, `localStorage`); with a hosting page, the
  page's file names are not kept in the stored Recent list. Without `?host=parent` the editor behaves as before.

- **What a hosting page changes about the editor** (`Services::keep_text_format` and
  `Services::hide_community_links`, both set by `apps/wordcraft-web/src/host.rs`, so only when a page frames the
  editor with `?host=parent`): a document opened from a text file (`.txt`, `.md`) is saved under its own name and in its
  own format, and counts as saved (upstream turns it into a `.docx` and leaves it unsaved); the links to upstream's
  community (Discord) are not shown (title bar, Help tab, File menu, About dialog, Options), and the `ui.discord`
  command does nothing. Upstream's own bridge now saves a file under the name it was opened with, as a desktop Save
  does (v0.11.0); what remains ours is that a text file counts as saved. Marked changes in
  `crates/ui-egui/src/services.rs` (the two fields), `app/files.rs` (`default_save_name`), `app/commands.rs` (the download
  branch of `execute`, `ui.discord`), the new file `host_guard.rs` (the small functions and their tests), `chrome/title_bar.rs`,
  `ribbon/review.rs`, `backstage.rs`, `credits.rs`, `dialogs/host.rs` and `options.rs`. Every other build behaves as before.

- **A hosting page opens the documents** (`Services::host_owns_documents`, set by
  `apps/wordcraft-web/src/host.rs`, so only when a page frames the editor with `?host=parent`): the editor does not
  switch to another document by itself, and the page's document is the only one and in the only window. Since v0.14.0
  upstream keeps several documents open and its own `discards_document` names `file.close` alone, so the guard stands on its
  own list (`switches_document`, new file `crates/ui-egui/src/host_guard.rs`): New, Open, Close, Close Document (by id),
  New from Template, Recover, Rename (v0.10.0: the next save would reach the page under another name), Switch Windows,
  New Window, Arrange All, View Side by Side, Synchronous Scrolling (v0.18.1: they arrange and pair windows), the Language packs
  (`proof.packs`, `proof.installPack`, `proof.removePack`: they ask the pinned list or download, and a hosted editor downloads nothing; in
  a browser the engine refuses them already, the guard makes it so in every build), Labels, Print Documents, an envelope or a merge made in a new document, and a comparison shown in the
  revised or a new document (the page's document would become an untitled one) are refused with a status message (`run` in
  `crates/ui-egui/src/app/commands.rs`); a test runs each of them in a hosted editor and another scans the engine for a
  command that adds, replaces, switches or closes a document without being named. New Window, Switch Windows, Labels and
  Finish & Merge have no button in a hosted ribbon (`ribbon/view.rs`, `ribbon/mailings.rs`). File › Home, New, Open, Recover
  (v0.10.0) and Close are not pages of the File menu (`backstage.rs`) and no Start screen shows (`app.rs`), and a document
  dropped on the editor is not taken (`opens_as_document`, asked by `apps/wordcraft-web/src/web.rs`); the page's own files arrive in an inbox of their own (`Services::host_inbox`, filled by
  `host.rs`), and only they lift the guard: a document picked or dropped by the person is refused by it; the file the page
  hands over still opens (`drain_inbox` lifts the guard for it). Before, File › New or Open in a hosted window replaced
  the document of the page with another one the page knew nothing about. Every other build behaves as before.

- **Our product's name in our builds** (new file `crates/ui-egui/src/brand.rs`): `brand::name()` is
  `NEOFFICE_PRODUCT_NAME` when the build sets it (only the build step of `neoffice-web.yml`: `NeoDoc`), upstream's name
  otherwise, so upstream's builds and every test run are unchanged. `i18n::tr` passes its result through
  `brand::rebrand`, which swaps the whole word `WordCraft` in every language without touching the catalogs (the licence
  line keeps it); the title bar, the window title, two error messages and the page that failed to start call
  `brand::name()` (marked lines in `app/commands.rs`, `os_window.rs`, `lib.rs`, `chrome/title_bar.rs`, `i18n.rs` and `apps/wordcraft-web/src/web.rs`). The page
  title and the loading text are ours in `apps/wordcraft-web/index.html`. Stored or compared names (storage folders,
  `WordCraft User`, `wordcraft:*` messages, `ai.storyteller.*`) and the native app keep upstream's.

- **French spelling, redone on upstream's `craft-proof`** (2026-11-12): upstream moved `crates/proof` out of the repository (v0.15.0) into
  craft-libs' `craft-proof`, and made French a downloaded Language pack (`fr.tar.zst`); a browser build can neither read a folder nor
  download. Our `crates/proof` is gone (the merge took upstream's deletion, our `fr/` module with it), and French is rebuilt on the new crate:
  **`craft-proof` comes from Neoffice's craft-libs fork** (`Cargo.toml`, `wordcraft-proof`, revision `9b86b0e`, whose `craft-proof` is that of `c85df71`, since 2026-12-24: `c09cc994`,
  the craft-libs revision this release pins, which has upstream's own French grammar and suggestions, merged with our generic commits described in
  that fork's `NEOFFICE_FORK_MARKERS.md`; before, `ffba833` on upstream's `d73e274`). Its French messages write French typography (`Mot répété : « a »` with no-break spaces, `french_cases.rs`). dictionaries a program carries inside itself
  (`craft_proof::embedded::embed_dictionary`), the affix engine's `watts`, `L'ALLEMAGNE` and KEEPCASE-homonym fixes (`Bit`, `Bar`), `km²` and
  `l'OTAN`, suggestions with an elision (`jai` is `j'ai` first, `dacord` is `d'accord`) and the wrong part of a hyphenated word, and French repeated-word and
  spacing checks. Here: the new file `crates/engine/src/french.rs` embeds the dictionary (`assets/spelling/fr/`, Grammalecte's "classique",
  MPL 2.0, the originals byte for byte and compressed, `ATTRIBUTION.md`, `NOTICE`) and hands it over once, when the first `Session` is made
  (`Session::new`, marked); nothing is inflated or parsed before French is first checked. French stays `ProofLang::Pack("fr-xx")`; every
  French region shares the one dictionary. The user's dictionaries folder is read before it; the French Language pack and the
  system's dictionaries after it (a browser has neither). Marked changes in `crates/engine/src/packs.rs` (the row of Options › Language
  says "Built in" for a language the build carries), `crates/ui-egui/src/options.rs` (the dictionary is listed with its name),
  `crates/ui-egui/src/ribbon/language.rs` (French (France) and (Switzerland) join the short list; upstream's `short_languages` and the
  menu's checks do the rest) and `crates/engine/Cargo.toml` (a dev-dependency). A French interface writes Switzerland's French unless the
  region is Belgium's, Canada's, Luxembourg's or Monaco's (`Session::region_french`, marked lines in `crates/ui-egui/src/app.rs`), and the
  blank file a hosting page hands over, which says `en-US` (the Drive's new document), follows it
  (`Session::adopt_editing_language_when_blank`, called from `drain_inbox` in `app/files.rs`); `i18n/neoffice.rs` names the three menu
  entries upstream's catalogs lack (Spanish (Latin America), Spanish (Uruguay), French (Switzerland)). `neoffice-web.yml` fails when the
  dictionary's label is not in the wasm.

- **The browser's Paste from the ribbon and the menus** (2026-12-01): in a browser only Ctrl+V's paste event carries the system
  clipboard; upstream's Paste, Keep Text Only and Merge Formatting from the ribbon or the right-click menu pasted the editor's own copy, or
  nothing. They now ask the browser to read the clipboard (`navigator.clipboard.read`, `readText` where `read` is missing) and run when the
  read arrives, with its text and HTML: the new file `crates/ui-egui/src/browser_clipboard.rs` (its four tests), `Services::read_clipboard_async`,
  `read_clipboard` in `apps/wordcraft-web/src/web.rs` (and the web-sys features `Clipboard`, `ClipboardItem`, `Navigator`), marked lines in
  `app.rs`, `app/commands.rs`, `lib.rs`, `window_ui.rs` and `i18n/neoffice.rs`. Upstream's v0.19.0 has no read of its own (its web Paste still
  pastes the editor's copy). Its Ctrl+Shift+V (text only, #1537) pastes the browser's paste event's text and never also starts our read: a test in
  `crates/ui-egui/src/keys/tests.rs` (marked) holds it. Ctrl+V too (2026-12-01, after a tester found the text pasted twice, already so in
  0.18.1): the browser sends Mod+V as a key and then a paste event; in upstream's
  v0.19.1 the key ran Paste too, which in this fork read the clipboard and pasted a second time. On the canvas of a browser build the key leaves
  the paste to the event (since v0.22.0 upstream's framework does it for Mod+V, `browser_clipboard::left_to_the_event` for Mod+Shift+V); with the
  canvas unfocused, where no paste event is taken, the key still reads. Its tests are in
  `keys/tests.rs` (marked).
  The icon of the ribbon's Paste, its key tip and the Paste of a field's own menu (2027-01-01): while the page or a field has the keyboard,
  upstream's framework asks the platform for the clipboard (`ViewportCommand::RequestPaste`), which eframe's web runner drops: the click did
  nothing. `browser_clipboard::answer_request` (called at the end of `WordApp::ui`) answers it with our read, and
  `browser_clipboard::take_field_paste` (called in the web shell's `raw_input_hook`) gives a field its text as a paste event. To be taken out
  when eframe's web runner answers `RequestPaste`.
- **The count of the Navigation pane's results** in the interface's language (`i18n::results_found`, 01.01.2027): upstream writes it in
  English (`panes/nav.rs`).

- **No link to the editor of origin, and no link in the editor's place** (2026-12-01): About has no link to upstream's site or its source on
  GitHub, hosted or not (`about_info_for` in `crates/ui-egui/src/credits.rs`, marked; a test in `host_guard.rs`); the licence line keeps
  the attribution. egui's hyperlinks open in the same tab unless a modifier key is held, which in a hosting page's frame replaced the editor:
  the new file `apps/wordcraft-web/src/links.rs` sends every link of a pass to a tab of its own (called at the end of `WebShell::ui`, marked).

- **A `.doc` written by macOS's `textutil`** (its MiniFAT, which no stream uses, is full of zeros; the `cfb` crate refuses it, and such a
  `.doc` opened as an empty document): the fork marked that MiniFAT free before reading (`cfb_guard::repair_unused_minifat`). Since v0.19.0 the
  reader is craft-libs' `craft-doc-binary`, which opens such a file as it is: the repair is gone (2026-12-01, `crates/doc/src/cfb_guard.rs` and
  `crates/docbin/src/lib.rs` are upstream's), and `crates/docbin/src/tests.rs` keeps the shared reader to it (a file built that way opens with
  its text, and no cut or bent copy of it panics the reader; marked).

- **No link out of the hosting page's site** (`WordApp::links_outside`, `host_guard.rs`; the same flag as the community links): upstream's
  v0.19.0 "Get the Missing Fonts" box (`crates/ui-egui/src/font_download.rs`) links to the font publishers' download pages (Microsoft's Aptos and
  Cascadia). In a hosted editor it does not come up by itself, the status bar's missing-fonts menu does not offer it, and opened by a command it
  has no Download button (marked lines in `font_download.rs` and `chrome/status_bar.rs`, a test in `font_download/tests.rs`). The fonts are still named, and
  Add Font… stays.

- **The merge of v0.19.1** (2026-12-01): upstream moved the formats (DOCX, RTF, ODF, the `.doc` reader, Markdown, HTML, LaTeX, MathML, ZIP,
  images, metafiles) into craft-libs crates at `93dac78c` (zip 9.1.0, past GHSA-m665-v7pm-7grj); the fork's clippy fixes in the table tests were
  made upstream too (taken). No upstream workflow of this release notifies a service or runs at night; `printing.yml` and `house-rules.yml` run on
  `main` and pull requests only, which this fork has none of.

- **The merge of v0.22.0** (2026-12-24): upstream moved the whole interface (title bar, ribbon, File page, dialogs, panes, status line) to craft-libs'
  shared framework, the `craft` facade. What moved with it, each adaptation carried by hand:
  - files the host hands over or takes back go through `craft::host::Files`: `Services::download`, `inbox` and `print_native` are gone. The bridge of
    `apps/wordcraft-web/src/host.rs` wraps the browser's `Files` (`HostedFiles`), so each save still starts a ticket of `host_saves.rs`; the tests
    use `test_harness::HostPage`;
  - the picker guard `picked_file_fits` is gone: a file picked for a picture, a font or a recipient list now comes back to the request that
    asked for it (`AfterPick`), it can no longer open as the document; a dropped document is still refused (`opens_as_document`);
  - the title bar, the search box and the status bar are files of their own (`chrome/title_bar.rs`, `chrome/search.rs`, `chrome/status_bar.rs`), the
    dialogs' table is `dialogs/host.rs` (`dialogs/dispatch.rs` is gone), the About dialog is `credits.rs`;
  - keys fire through the framework's command board (`app/command_board.rs`), so `browser_paste_follows` of `keys/shortcuts.rs` is gone: the
    framework itself leaves Mod+V to the browser's paste event. For Mod+Shift+V it takes the key and the event for one shortcut and drops the
    event's text, so the web shell keeps it (`browser_clipboard::note_paste_event`) for Keep Text Only (`with_the_event_s_text`);
    both tests stay in `keys/tests.rs`;
  - the shell runs the window's body twice a frame, once to measure: the Nora pane is not drawn in the measuring run (`panes/host.rs`);
  - six new commands are the person's, not Nora's (`THE_PERSON_S`): the defaults of future documents and an embedded object's file;
  - the names of Gujarati and Hindi (`options.rs`) are upstream's now;
  - Quit (`ui.quit`), new here, is among the commands a hosting page keeps for itself (`host_guard.rs`).
  - the font boxes list the framework's catalog, which scans the computer's folders on a thread: a browser has neither, and the box stayed closed on
    "Loading fonts…" (upstream's own build too). `widgets/web_catalog.rs` tells it the program's fonts and those added (`FontDb::added_files`);
  - 953 strings of the new interface, the framework's own among them, have no French in craft-i18n: `crates/ui-egui/i18n/neoffice-fr.tsv` holds
    ours, which `build.rs` adds to the shared French catalog; a row upstream has always wins;
  - a hosting page's name for the person is kept out of the stored preferences by the app itself (`Services::stored_author`): the web shell put
    the browser's own back after each save, which made a hosted editor save, and draw, at every frame;
  - File › Print › « Save these pages as PDF » hands the pages over in a browser (upstream asks where to save, which a browser cannot do);
  - the browser build is compiled for size (`neoffice-web.yml`): upstream's code doubled between v0.19.1 and v0.22.0.
  New upstream workflows (`nightly*.yml`, `cache-prune.yml`, `notify-services.yml`) are disabled on this fork, like its others.

- **A document open for reading only** (26.12.2026): the page that frames the editor sends `readOnly: true` with a file the person may only
  view, and the editor refuses every change; reading, finding, copying, zooming and exporting stay. Before, they could type, and nothing
  was kept. In the engine: `crates/engine/src/session.rs` (`Session::view_only`), `cmd/protect.rs` (`VIEW_ONLY`, `view_only_refuses`) and `session/run.rs`; upstream only refuses changes under Restrict Editing, which is written in the document and which the person can stop. The commands that say they change nothing and do (an empty header made to be edited, Apply Styles, a mail merge) are put back once they have run. The Markdown source text is put back too (`md_source.rs`).
  In the window: `Services::host_view_only`, `crates/ui-egui/src/app/files.rs`, `app/frame.rs` (the sentence of the status bar). Tests: `cmd/protect/tests.rs`, `host_guard.rs`.
- **A ready request to file the document** with a customer or a project, last on Nora's empty page, only when the page named the file
  (`pane_words` of `crates/ui-egui/src/nora_pane.rs`, 26.12.2026).

## Files that cannot carry a comment

| File | Why it is ours |
|---|---|
| `assets/spelling/fr/fr.aff.deflate`, `assets/spelling/fr/fr.dic.deflate` | The Grammalecte French dictionary (MPL 2.0), compressed byte for byte; the French dictionary the build carries (`crates/engine/src/french.rs`). Source, licence and SHA-256 in `ATTRIBUTION.md`. |
| `Cargo.lock` | Lists `craft-nora` and `craft-nora-ui` (git, from Neoffice's `craft-libs` fork) for the Nora pane, and `craft-proof` from the same fork (French). On a merge conflict, take upstream's file and run `cargo metadata`: cargo writes our entries back. Since 2026-12-01 it also takes `url` 2.5.9 (and `form_urlencoded` 1.2.3) where v0.19.1 has 2.5.8 (RUSTSEC-2026-0592; `url` is only in the desktop build, through `webbrowser`): `cargo update -p url --precise 2.5.9` after taking upstream's file, until upstream's lock has it. |
