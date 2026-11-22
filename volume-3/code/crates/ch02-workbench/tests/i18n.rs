//! Language negotiation, fallbacks, plurals and numbers.

use std::collections::HashMap;
use std::sync::Arc;

use ch02_workbench::i18n::Localization;
use fluent_bundle::{FluentArgs, FluentResource};

fn german() -> HashMap<String, Arc<FluentResource>> {
    let text = include_str!("../assets/i18n/de/workbench.ftl").to_owned();
    let resource = FluentResource::try_new(text).expect("the German texts parse");
    HashMap::from([("de".to_owned(), Arc::new(resource))])
}

fn count(n: usize) -> FluentArgs<'static> {
    let mut args = FluentArgs::new();
    args.set("count", n);
    args
}

#[test]
fn a_regional_request_finds_the_language() {
    let l = Localization::new("de-CH", &german());
    assert_eq!(l.language().to_string(), "de");
    assert_eq!(l.text("menu-file"), "Datei");
}

#[test]
fn an_unknown_language_gets_english() {
    let l = Localization::new("fr", &german());
    assert_eq!(l.language().to_string(), "en");
    assert_eq!(l.text("menu-file"), "File");
}

#[test]
fn plurals_follow_the_language() {
    let en = Localization::new("en", &german());
    let de = Localization::new("de", &german());
    assert_eq!(
        en.text_with("status-blocked", &count(0)),
        "No station waiting"
    );
    assert_eq!(
        en.text_with("status-blocked", &count(1)),
        "One station waiting"
    );
    assert_eq!(
        en.text_with("status-blocked", &count(3)),
        "3 stations waiting"
    );
    assert_eq!(
        de.text_with("status-blocked", &count(3)),
        "3 Stationen warten"
    );
}

#[test]
fn numbers_use_the_languages_decimal_separator() {
    assert_eq!(Localization::new("en", &german()).number(21.456, 1), "21.5");
    assert_eq!(Localization::new("de", &german()).number(21.456, 1), "21,5");
}

#[test]
fn a_missing_translation_falls_back_to_english_and_a_missing_message_shows_its_id() {
    let mut files = german();
    let partial = FluentResource::try_new("menu-file = Datei\n".to_owned()).unwrap();
    files.insert("de".to_owned(), Arc::new(partial));
    let l = Localization::new("de", &files);
    assert_eq!(l.text("menu-file"), "Datei");
    assert_eq!(l.text("menu-view"), "View");
    assert_eq!(l.text("no-such-message"), "<no-such-message>");
}

#[test]
fn pseudo_localization_accents_and_lengthens() {
    let l = Localization::new("en-XA", &german());
    let text = l.text("menu-file");
    assert_ne!(text, "File");
    assert!(text.starts_with("Fílé"), "{text}");
    assert!(text.chars().count() > "File".len());
}

/// The ids of the messages in a translation file.
fn message_ids(ftl: &str) -> std::collections::BTreeSet<&str> {
    ftl.lines()
        .filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase()))
        .filter_map(|line| line.split_once('='))
        .map(|(id, _)| id.trim())
        .collect()
}

#[test]
fn the_german_file_translates_every_english_message() {
    let english = message_ids(include_str!("../assets/i18n/en/workbench.ftl"));
    let german = message_ids(include_str!("../assets/i18n/de/workbench.ftl"));
    let missing: Vec<_> = english.difference(&german).collect();
    assert!(missing.is_empty(), "missing in German: {missing:?}");
}

#[test]
fn every_text_of_the_docking_crate_has_a_message() {
    for language in ["en", "de"] {
        // A missing message would show as its id, `<dock-...>`.
        let texts = Localization::new(language, &german()).dock_translations();
        let texts = format!("{texts:?}");
        assert!(!texts.contains("<dock-"), "{language}: {texts}");
    }
}

#[test]
fn numbers_from_plain_data_still_pick_the_plural() {
    use ch02_workbench::cell::Arg;
    let l = Localization::new("en", &german());
    let one = l.args(&[("count", Arg::Number(1.0))]);
    let three = l.args(&[("count", Arg::Number(3.0))]);
    assert_eq!(l.text_with("status-blocked", &one), "One station waiting");
    assert_eq!(l.text_with("status-blocked", &three), "3 stations waiting");
}
