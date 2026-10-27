//! The workbench in English and German, with Project Fluent (Chapter 2's
//! `i18n`, through `fluent-bundle`; Chapter 2 keeps it next to
//! `bevy_fluent` 0.16, which cannot compile a language in).
//!
//! Chapter 2 loads its translations as assets and follows edits to them;
//! the twin's workbench compiles both of its languages in, so that it has
//! all its texts from the first frame and needs no asset folder of its own.

use std::borrow::Cow;
use std::sync::Arc;

use bevy::prelude::*;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use fluent_langneg::{NegotiationStrategy, negotiate_languages};
use unic_langid::LanguageIdentifier;

/// The languages the workbench offers, each named in its own language.
/// `en-XA` is pseudo-localized English, which shows untranslated text.
pub const LANGUAGES: [(&str, &str); 3] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("en-XA", "Pseudo (en-XA)"),
];
pub const PSEUDO: &str = "en-XA";

const ENGLISH: &str = include_str!("../assets/i18n/en/workbench.ftl");
const GERMAN: &str = include_str!("../assets/i18n/de/workbench.ftl");

type Bundle = FluentBundle<Arc<FluentResource>>;

/// The texts of the language in use, with English behind them.
#[derive(Resource)]
pub struct Localization {
    language: LanguageIdentifier,
    bundle: Bundle,
    english: Bundle,
    decimal_comma: bool,
}

fn resource(text: &str) -> Arc<FluentResource> {
    let resource = FluentResource::try_new(text.to_owned()).unwrap_or_else(
        |(resource, errors)| {
            for error in errors {
                warn!("translations: {error}");
            }
            resource
        },
    );
    Arc::new(resource)
}

impl Localization {
    /// The best language for `requested`: "de-CH" finds German, "fr" finds
    /// nothing and gets English.
    pub fn new(requested: &str) -> Self {
        let english_id: LanguageIdentifier = "en".parse().expect("a valid id");
        let available: Vec<LanguageIdentifier> = LANGUAGES
            .iter()
            .filter_map(|(id, _)| id.parse().ok())
            .collect();
        let requested: Vec<LanguageIdentifier> =
            requested.parse().into_iter().collect();
        let language = negotiate_languages(
            &requested,
            &available,
            Some(&english_id),
            NegotiationStrategy::Lookup,
        )[0]
        .clone();
        let english = bundle_for(&english_id, resource(ENGLISH));
        let text = match language.language.as_str() {
            "de" => GERMAN,
            _ => ENGLISH,
        };
        let mut bundle = bundle_for(&language, resource(text));
        if language == PSEUDO {
            bundle.set_transform(Some(pseudo));
        }
        Self {
            decimal_comma: language.language.as_str() == "de",
            language,
            bundle,
            english,
        }
    }

    pub fn language(&self) -> &LanguageIdentifier {
        &self.language
    }

    pub fn text(&self, id: &str) -> String {
        self.format(id, None)
    }

    pub fn text_with(&self, id: &str, args: &FluentArgs) -> String {
        self.format(id, Some(args))
    }

    /// The language first, then English; a message missing from both shows
    /// its id.
    fn format(&self, id: &str, args: Option<&FluentArgs>) -> String {
        for bundle in [&self.bundle, &self.english] {
            if let Some(pattern) = bundle.get_message(id).and_then(|m| m.value()) {
                let mut errors = Vec::new();
                let text = bundle.format_pattern(pattern, args, &mut errors);
                for error in errors {
                    warn!("message {id}: {error}");
                }
                return text.into_owned();
            }
        }
        format!("<{id}>")
    }

    /// A number with a fixed count of decimals, in the language's notation.
    pub fn number(&self, value: f64, decimals: usize) -> String {
        let text = format!("{value:.decimals$}");
        if self.decimal_comma {
            text.replace('.', ",")
        } else {
            text
        }
    }

    /// The docking crate's own texts.
    pub fn dock_translations(&self) -> egui_dock::Translations {
        let t = |id| self.text(id);
        egui_dock::Translations {
            tab_context_menu: egui_dock::TabContextMenuTranslations {
                close_button: t("dock-close"),
                eject_button: t("dock-eject"),
                hide_tab_bar_button: t("dock-hide-tab-bar"),
                show_tab_bar_button: t("dock-show-tab-bar"),
            },
            leaf: egui_dock::LeafTranslations {
                close_button_disabled_tooltip: t("dock-close-disabled"),
                close_all_button: t("dock-close-window"),
                close_all_button_menu_hint: t("dock-close-window-menu-hint"),
                close_all_button_modifier_hint: t("dock-close-window-modifier-hint"),
                close_all_button_modifier_menu_hint: t(
                    "dock-close-window-modifier-menu-hint",
                ),
                close_all_button_disabled_tooltip: t("dock-close-window-disabled"),
                minimize_button: t("dock-minimize"),
                minimize_button_menu_hint: t("dock-minimize-menu-hint"),
                minimize_button_modifier_hint: t("dock-minimize-modifier-hint"),
                minimize_button_modifier_menu_hint: t(
                    "dock-minimize-modifier-menu-hint",
                ),
            },
        }
    }
}

fn bundle_for(language: &LanguageIdentifier, resource: Arc<FluentResource>) -> Bundle {
    let mut bundle = Bundle::new_concurrent(vec![language.clone()]);
    // No Unicode isolation marks: they would end up in exported CSV files
    // (Chapter 2).
    bundle.set_use_isolating(false);
    if let Err(errors) = bundle.add_resource(resource) {
        for error in errors {
            warn!("{language}: {error:?}");
        }
    }
    bundle
}

/// Chapter 2's pseudo-localization: accented look-alikes and a third more
/// length.
fn pseudo(text: &str) -> Cow<'_, str> {
    let mut out = String::with_capacity(2 * text.len());
    for c in text.chars() {
        out.push(match c {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ö',
            'u' => 'ü',
            'c' => 'ç',
            'n' => 'ñ',
            's' => 'š',
            'A' => 'Å',
            'E' => 'É',
            'O' => 'Ø',
            'S' => 'Š',
            other => other,
        });
    }
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    out.extend(std::iter::repeat_n('~', letters.div_ceil(3)));
    Cow::Owned(out)
}

/// The language the user asked for; `Localization` follows it.
#[derive(Resource)]
pub struct RequestedLanguage(pub String);

pub(crate) fn follow_requested_language(
    requested: Res<RequestedLanguage>,
    mut localization: ResMut<Localization>,
) {
    if requested.is_changed() {
        *localization = Localization::new(&requested.0);
    }
}
