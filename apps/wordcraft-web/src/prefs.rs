//! Preferences between visits (#2132): the same [`Prefs`] the desktop app keeps in its settings
//! file (theme, interface size, recent symbols, editing options…), kept by the settings store in the
//! browser's `localStorage`. A value stored by an earlier build under `wordcraft.ui` is imported once.

// //// Neoffice — only `open` uses them now (see `HostAuthor`), and it is the browser's.
#[cfg(target_arch = "wasm32")]
use craft::settings::SharedSettings;
#[cfg(target_arch = "wasm32")]
use wordcraft_ui_egui::prefs::Prefs;

/// Opens the settings store over the browser's `localStorage`. Changes are written at once on the
/// next tick: a reload or closed tab never runs exit code.
#[cfg(target_arch = "wasm32")]
pub fn open() -> (SharedSettings<Prefs>, craft::settings::LoadReport) {
    use std::sync::Arc;
    use std::time::Duration;

    use craft::settings::{LegacyFile, LocalStorageFiles, Location, OpenOptions, SettingsStore};
    use wordcraft_ui_egui::prefs::legacy_ui_json_slots;

    /// Largest stored value read back (`localStorage` holds about 5 MB per site).
    const MAX_STORED: usize = 4 << 20;
    let options = OpenOptions::new(Location::Dir("wordcraft".into()))
        .files(Arc::new(LocalStorageFiles::new(MAX_STORED)))
        .debounce(Duration::ZERO)
        .legacy(vec![LegacyFile { paths: vec!["wordcraft.ui".into()], parse: legacy_ui_json_slots }]);
    let (store, report) = SettingsStore::open_with(options);
    (SharedSettings::new(store), report)
}

/// A host page's name for the user (`?author=`) and the user's own. The session signs with the
/// host's name, but the store keeps the user's own, which a visit outside the host would restore.
pub struct HostAuthor {
    host: String,
    own: String,
}

impl HostAuthor {
    /// The rule for a session that signs with `host` while `own` stays stored; `None` when they are
    /// the same name.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn new(host: &str, own: &str) -> Option<Self> {
        (host != own).then(|| Self { host: host.to_string(), own: own.to_string() })
    }

    /// The name to keep in the store in place of `stored`: the user's own when `stored` is the
    /// host's, `None` when `stored` stays as it is. A name the user chose in File › Options differs
    /// from the host's and is stored as usual.
    pub fn stored_author(&self, stored: Option<&str>) -> Option<&str> {
        (stored == Some(self.host.as_str())).then_some(self.own.as_str())
    }
    // //// Neoffice — upstream's `keep_own_author`, which put the name back in the store after each save, is gone: the app never hands
    // the host's name over (`Services::stored_author`).
}

#[cfg(test)]
mod tests {
    use super::*;

    // //// Neoffice — the rule alone: the app applies it as it writes its preferences (`Services::stored_author`), which
    // wordcraft-ui-egui's `a_hosted_visit_keeps_the_browser_s_own_name_and_rests` tests with a store.
    /// A host page's name for the user signs the visit but isn't stored; a name the user then
    /// chooses is.
    #[test]
    fn host_author_is_not_stored() {
        // //// Neoffice — no store here: see above.
        let rule = HostAuthor::new("rob", "Grace Hopper").unwrap();
        assert_eq!(rule.stored_author(Some("rob")), Some("Grace Hopper"));
        assert_eq!(rule.stored_author(Some("Rob Hones")), None);
        assert!(HostAuthor::new("same", "same").is_none());
    }
}
