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
