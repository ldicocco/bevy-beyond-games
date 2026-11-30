//! `bevy_fluent` 0.16 with the workbench's translation files: its fallback
//! chain, its isolation marks, requests written as strings, and two ways in
//! which one mistake costs every language.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::asset::{AssetLoadError, LoadState, LoadedFolder};
use bevy::prelude::*;
use bevy_fluent::prelude::*;
use ch02_workbench::i18n::{FtlFile, FtlLoader};
use fluent_content::Content;
use unic_langid::LanguageIdentifier;

fn id(text: &str) -> LanguageIdentifier {
    text.parse().unwrap()
}

/// An app with `bevy_fluent`, the folder `i18n` of `assets` loading in it,
/// and `before`/`after` adding plugins or loaders around `FluentPlugin`.
fn load_folder(
    assets: &Path,
    before: impl FnOnce(&mut App),
    after: impl FnOnce(&mut App),
) -> (App, Handle<LoadedFolder>) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: assets.display().to_string(),
            ..default()
        },
    ));
    before(&mut app);
    app.add_plugins(FluentPlugin);
    after(&mut app);
    app.insert_resource(Locale::new(id("de")).with_default(id("en")));
    let folder = app.world().resource::<AssetServer>().load_folder("i18n");
    // Loading runs on other threads; update until the folder has settled.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        app.update();
        let state = app.world().resource::<AssetServer>().load_state(&folder);
        if state.is_loaded() || state.is_failed() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (app, folder)
}

fn workbench_assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn localization(
    app: &mut App,
    folder: &Handle<LoadedFolder>,
    requested: &str,
) -> Localization {
    app.world_mut()
        .insert_resource(Locale::new(id(requested)).with_default(id("en")));
    let mut state =
        bevy::ecs::system::SystemState::<LocalizationBuilder>::new(app.world_mut());
    state.get(app.world()).unwrap().build(folder)
}

#[test]
fn the_chain_runs_through_every_matching_language_to_the_default() {
    let (mut app, folder) = load_folder(&workbench_assets(), |_| {}, |_| {});
    let chain = |app: &mut App, requested| {
        let l = localization(app, &folder, requested);
        l.locales().map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(chain(&mut app, "de-CH"), ["de", "en"]);
    assert_eq!(chain(&mut app, "fr"), ["en"]);
    // No pseudo-English: `bevy_fluent`'s bundles take no transform.
    assert_eq!(chain(&mut app, "en-XA"), ["en"]);
}

#[test]
fn a_regional_file_comes_before_its_language() {
    let available = [id("de"), id("de-AT"), id("en")];
    let locale = Locale::new(id("de-AT")).with_default(id("en"));
    let chain: Vec<String> = locale
        .fallback_chain(available.iter())
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(chain, ["de-AT", "de", "en"]);
}

#[test]
fn placeables_keep_their_isolation_marks() {
    let (mut app, folder) = load_folder(&workbench_assets(), |_| {}, |_| {});
    let l = localization(&mut app, &folder, "de");
    assert_eq!(
        l.content("status-blocked?count=3").unwrap(),
        "\u{2068}3\u{2069} Stationen warten"
    );
}

#[test]
fn a_decimal_point_in_a_string_request_ends_the_id() {
    let (mut app, folder) = load_folder(&workbench_assets(), |_| {}, |_| {});
    let l = localization(&mut app, &folder, "en");
    assert!(
        l.content("alarm-high?value=21,5&limit=20,0&unit=°C")
            .is_some()
    );
    // Read as the id "alarm-high?value=21" with the attribute "5&limit=...".
    assert_eq!(l.content("alarm-high?value=21.5&limit=20.0&unit=°C"), None);
}

#[test]
fn a_second_ftl_loader_registered_later_fails_the_whole_folder() {
    // Registered before `FluentPlugin`, the chapter's loader is harmless.
    let chapter_loader = |app: &mut App| {
        app.init_asset::<FtlFile>().register_asset_loader(FtlLoader);
    };
    let (app, folder) = load_folder(&workbench_assets(), chapter_loader, |_| {});
    assert!(
        app.world()
            .resource::<AssetServer>()
            .load_state(&folder)
            .is_loaded()
    );

    // Registered after it, it is the loader of every untyped `.ftl` load,
    // the manifests' among them: `bevy_fluent`'s bundle loader unwraps a
    // `ResourceAsset` it did not get and panics (on an IO thread; Bevy
    // catches it), and the folder fails with it.
    let (app, folder) = load_folder(&workbench_assets(), |_| {}, chapter_loader);
    let state = app.world().resource::<AssetServer>().load_state(&folder);
    let LoadState::Failed(error) = state else {
        panic!("expected a failed folder, got {state:?}");
    };
    assert!(
        matches!(*error, AssetLoadError::AssetLoaderPanic { .. }),
        "{error}"
    );
}

#[test]
fn a_manifest_naming_a_missing_file_fails_every_language() {
    let assets =
        std::env::temp_dir().join(format!("ch02-bevy-fluent-{}", std::process::id()));
    for language in ["en", "de"] {
        let dir = assets.join("i18n").join(language);
        std::fs::create_dir_all(&dir).unwrap();
        let source = workbench_assets().join("i18n").join(language);
        for file in ["workbench.ftl", "workbench.ftl.ron"] {
            std::fs::copy(source.join(file), dir.join(file)).unwrap();
        }
    }
    let french = assets.join("i18n/fr");
    std::fs::create_dir_all(&french).unwrap();
    std::fs::write(
        french.join("workbench.ftl.ron"),
        "(locale: \"fr\", resources: [\"atelier.ftl\"])",
    )
    .unwrap();

    let (app, folder) = load_folder(&assets, |_| {}, |_| {});
    let state = app.world().resource::<AssetServer>().load_state(&folder);
    std::fs::remove_dir_all(&assets).unwrap();
    // One French file is missing, and German and English are gone too.
    assert!(state.is_failed(), "{state:?}");
}
