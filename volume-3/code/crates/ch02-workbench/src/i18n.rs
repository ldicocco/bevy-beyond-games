//! Localization with Project Fluent: translation files as assets, a
//! fallback chain to English, plurals, numbers, and pseudo-localization.
//!
//! `bevy_fluent`, the Bevy plugin for Fluent, had no release for Bevy 0.20
//! when this module was written, so it does that job with `fluent-bundle`
//! directly, which does not depend on Bevy at all. It keeps doing it next
//! to `bevy_fluent` 0.16 (`ch02_bevy_fluent`): English compiled in, bundles
//! without isolation marks, and pseudo-localization.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use fluent_langneg::{NegotiationStrategy, negotiate_languages};
use unic_langid::LanguageIdentifier;

use crate::cell::Arg;

/// The languages the workbench offers, each with its name in its own
/// language. `en-XA` is the conventional code for pseudo-localized English.
pub const LANGUAGES: [(&str, &str); 3] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("en-XA", "Pseudo (en-XA)"),
];
/// The language that pseudo-localizes English.
pub const PSEUDO: &str = "en-XA";

// ANCHOR: loader
/// A parsed `.ftl` file. `FluentResource` keeps its source text and the
/// syntax tree that points into it; the `Arc` lets several bundles share it.
#[derive(Asset, TypePath)]
pub struct FtlFile(pub Arc<FluentResource>);

#[derive(Default, TypePath)]
pub struct FtlLoader;

impl AssetLoader for FtlLoader {
    type Asset = FtlFile;
    type Settings = ();
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<FtlFile, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let text = String::from_utf8(bytes)?;
        // Fluent recovers from syntax errors: a broken message becomes
        // "junk" and the rest of the file still works. A translator's typo
        // should cost one message, not the whole language.
        let resource = match FluentResource::try_new(text) {
            Ok(resource) => resource,
            Err((resource, errors)) => {
                for error in errors {
                    warn!("{}: {error}", load_context.path());
                }
                resource
            }
        };
        Ok(FtlFile(Arc::new(resource)))
    }

    fn extensions(&self) -> &[&str] {
        &["ftl"]
    }
}
// ANCHOR_END: loader

// ANCHOR: english
/// English is compiled in. The tool has text from its first frame on, and a
/// message missing from a translation falls back to it.
const ENGLISH: &str = include_str!("../assets/i18n/en/workbench.ftl");
// ANCHOR_END: english

type Bundle = FluentBundle<Arc<FluentResource>>;

// ANCHOR: localization
/// The texts of the language in use, with English behind them.
#[derive(Resource)]
pub struct Localization {
    language: LanguageIdentifier,
    bundle: Bundle,
    english: Bundle,
    decimal_comma: bool,
}

impl Localization {
    /// Picks the best language for `requested` among those with a file in
    /// `files` (plus English and pseudo-English), and builds its bundle.
    pub fn new(requested: &str, files: &HashMap<String, Arc<FluentResource>>) -> Self {
        let english_resource = Arc::new(
            FluentResource::try_new(ENGLISH.to_owned())
                .expect("the English texts parse"),
        );
        let default: LanguageIdentifier = "en".parse().expect("a valid language id");
        let mut available = vec![default.clone(), PSEUDO.parse().expect("a valid id")];
        available.extend(files.keys().filter_map(|id| id.parse().ok()));
        let requested: Vec<LanguageIdentifier> =
            requested.parse().into_iter().collect();
        // "de-CH" finds "de"; "fr" finds nothing and gets the default.
        let language = negotiate_languages(
            &requested,
            &available,
            Some(&default),
            NegotiationStrategy::Lookup,
        )[0]
        .clone();

        let english = bundle_for(&default, english_resource.clone());
        let resource = files
            .get(&language.to_string())
            .cloned()
            .unwrap_or(english_resource);
        let mut bundle = bundle_for(&language, resource);
        if language == PSEUDO {
            bundle.set_transform(Some(pseudo));
        }
        Self {
            decimal_comma: uses_decimal_comma(&language),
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

    /// The language's bundle first, then English; a message missing from
    /// both shows its id, which is easy to spot and to search for.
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
    // ANCHOR_END: localization

    // ANCHOR: number
    /// A number with a fixed count of decimals, in the language's notation.
    /// Fluent selects plural forms, but `fluent-bundle` writes numbers with
    /// Rust's `f64` formatting in every language, so the views format
    /// decimals themselves and hand Fluent the finished text.
    pub fn number(&self, value: f64, decimals: usize) -> String {
        let text = format!("{value:.decimals$}");
        if self.decimal_comma {
            text.replace('.', ",")
        } else {
            text
        }
    }
    // ANCHOR_END: number

    /// Arguments for a message from plain data. Numbers stay numbers, so
    /// that Fluent can pick the plural form.
    pub fn args(&self, pairs: &[(&'static str, Arg)]) -> FluentArgs<'static> {
        let mut args = FluentArgs::new();
        for (name, value) in pairs {
            match value {
                Arg::Text(text) => args.set(*name, FluentValue::from(text.clone())),
                Arg::Number(n) => args.set(*name, FluentValue::from(*n)),
            }
        }
        args
    }

    /// The docking crate's own texts (its tab menu and window buttons).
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
    // Fluent wraps every placeable in Unicode isolation marks (U+2068,
    // U+2069) so that a right-to-left name displays correctly inside
    // left-to-right text. egui draws nothing for them, but they stay in the
    // string: in an exported CSV file or a copied cell they are invisible
    // characters that break searching and comparing. This tool shows no
    // right-to-left text, so it turns them off.
    bundle.set_use_isolating(false);
    if let Err(errors) = bundle.add_resource(resource) {
        for error in errors {
            warn!("{language}: {error:?}");
        }
    }
    bundle
}

/// Languages that write 21,5 rather than 21.5. A real tool takes this from
/// a locale library such as ICU4X; the workbench needs only two languages.
fn uses_decimal_comma(language: &LanguageIdentifier) -> bool {
    matches!(language.language.as_str(), "de" | "fr" | "it" | "es" | "nl")
}

// ANCHOR: pseudo
/// Pseudo-localization: accented look-alikes, so that text that bypasses
/// the translation files stands out, and a third more length, about what
/// German needs, so that labels that would be clipped are clipped now.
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
// ANCHOR_END: pseudo

/// The language the user asked for; `Localization` follows it.
#[derive(Resource)]
pub struct RequestedLanguage(pub String);

/// The translation files, by language.
#[derive(Resource, Default)]
struct TranslationFiles(HashMap<String, Handle<FtlFile>>);

/// Translation files as assets, and a `Localization` that follows
/// `RequestedLanguage`.
pub struct LocalizationPlugin {
    /// The language requested at start.
    pub language: String,
}

impl Plugin for LocalizationPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<FtlFile>()
            .register_asset_loader(FtlLoader)
            .insert_resource(RequestedLanguage(self.language.clone()))
            .insert_resource(Localization::new(&self.language, &HashMap::new()))
            .init_resource::<TranslationFiles>()
            .add_systems(Startup, load_translations)
            .add_systems(PreUpdate, rebuild_localization);
    }
}

fn load_translations(
    asset_server: Res<AssetServer>,
    mut files: ResMut<TranslationFiles>,
) {
    for (id, _) in LANGUAGES {
        if id != "en" && id != PSEUDO {
            let handle = asset_server.load(format!("i18n/{id}/workbench.ftl"));
            files.0.insert(id.to_owned(), handle);
        }
    }
}

// ANCHOR: rebuild
/// Rebuilds the localization when the user picks another language, and when
/// a translation file finishes loading or changes on disk (hot reloading).
fn rebuild_localization(
    requested: Res<RequestedLanguage>,
    files: Res<TranslationFiles>,
    assets: Res<Assets<FtlFile>>,
    mut events: MessageReader<AssetEvent<FtlFile>>,
    mut localization: ResMut<Localization>,
) {
    let files_changed = events
        .read()
        .any(|e| matches!(e, AssetEvent::Added { .. } | AssetEvent::Modified { .. }));
    if !requested.is_changed() && !files_changed {
        return;
    }
    let loaded: HashMap<String, Arc<FluentResource>> = files
        .0
        .iter()
        .filter_map(|(id, handle)| Some((id.clone(), assets.get(handle)?.0.clone())))
        .collect();
    *localization = Localization::new(&requested.0, &loaded);
}
// ANCHOR_END: rebuild
