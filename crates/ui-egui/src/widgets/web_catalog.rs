// //// Neoffice — added file (no upstream equivalent): what the font boxes list in a browser.

//! The font boxes list the framework's catalog, which finds its fonts by scanning the computer's folders on a thread. A browser
//! has neither: the scan never ends, and the box stays on « Loading fonts… », closed. Here the catalog is told what the
//! browser's editor draws with: the fonts in the program, those the person added or loaded from the computer, and those of the
//! documents opened. (craft-libs scans on the calling thread since after v0.22.0, which opens the box on an empty list: this
//! stays needed until upstream lists the program's fonts.)

use std::sync::{Arc, Mutex, PoisonError};

use craft::font_manager::craft_font_catalog::Limits;
use craft::font_manager::{Catalog, Source};
use wordcraft_fonts::FontDb;

/// What the catalog was last told.
#[derive(Default)]
struct Told {
    /// [`FontDb::generation`] then; `None` before the first time.
    generation: Option<u64>,
    /// The files added, held so that a file's address stays its own.
    files: Vec<Arc<Vec<u8>>>,
}

/// Brings `catalog` up to the fonts of the app's database: nothing to do unless a font came or went.
#[cfg(target_arch = "wasm32")]
pub(super) fn follow_the_app(catalog: &Catalog) {
    static TOLD: Mutex<Option<Told>> = Mutex::new(None);
    follow(catalog, FontDb::global(), &TOLD);
}

fn follow(catalog: &Catalog, db: &FontDb, told: &Mutex<Option<Told>>) {
    let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
    let told = told.get_or_insert_with(Told::default);
    let generation = db.generation();
    if told.generation == Some(generation) {
        return;
    }
    if told.generation.is_none() {
        for font in wordcraft_fonts::bundled() {
            if let Err(e) = catalog.add_static(font, Source::Bundled) {
                log::warn!("the font list lacks a font of the program: {e}");
            }
        }
        // The first scan, on this thread: it finds no folder, and the catalog is then ready.
        catalog.rescan();
    }
    told.generation = Some(generation);
    let files = db.added_files();
    // A font that went (Remove Font) takes the others with it, which come back below: the catalog forgets by source.
    if told.files.iter().any(|old| !files.iter().any(|file| Arc::ptr_eq(old, file))) {
        catalog.remove_added(Source::User);
        told.files.clear();
    }
    for file in files {
        if told.files.iter().any(|known| Arc::ptr_eq(known, &file)) {
            continue;
        }
        if let Err(e) = catalog.add_bytes(file.to_vec(), Source::User, &Limits::default()) {
            log::warn!("the font list lacks a font that was added: {e}");
        }
        told.files.push(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font no other here is: the program's last one under another name, of the same length in its name table.
    fn another_font() -> Vec<u8> {
        let utf16 = |text: &str| text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        let mut font = wordcraft_fonts::bundled().last().unwrap().to_vec();
        let (old, new) = (utf16("JetBrains"), utf16("Neighbour"));
        for at in 0..font.len() - old.len() {
            if font[at..].starts_with(&old) {
                font[at..at + new.len()].copy_from_slice(&new);
            }
        }
        font
    }

    /// The browser's font list: ready with the program's fonts at once, then with a font the person added, and without it once
    /// it is removed, the program's staying.
    #[test]
    fn the_list_follows_the_fonts_of_the_app() {
        let (catalog, db, told) = (Catalog::of_files(Vec::new()), FontDb::test_fonts(), Mutex::new(None));
        assert!(!catalog.is_ready());
        follow(&catalog, &db, &told);
        assert!(catalog.is_ready(), "the box opens");
        assert!(catalog.family("Inter").is_some() && catalog.family("Source Serif 4").is_some());
        assert!(catalog.family("Neighbour Mono").is_none());

        db.install_font("neighbour.ttf", &another_font()).unwrap();
        assert_eq!(db.added_files().len(), 1, "the program's own fonts are not files that were added");
        follow(&catalog, &db, &told);
        assert!(catalog.family("Neighbour Mono").is_some(), "the added font is listed");
        let faces = catalog.faces().len();
        follow(&catalog, &db, &told);
        assert_eq!(catalog.faces().len(), faces, "once");

        db.remove_user_font("Neighbour Mono").unwrap();
        follow(&catalog, &db, &told);
        assert!(catalog.family("Neighbour Mono").is_none());
        assert!(catalog.family("Inter").is_some());
    }
}
