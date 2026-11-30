// harness: headless
//! `bevy_fluent` 0.16 next to the chapter's localization, without a window:
//! the workbench's two translation files loaded as a folder through
//! `bevy_fluent`'s manifests, and as the chapter's `Localization`; the
//! languages each picks for a request, the same messages from both, and
//! what the two do differently: text before anything has loaded, isolation
//! marks, a missing message, and requests written as strings.
//!
//! Run with: `cargo run -p ch02-workbench --example ch02_bevy_fluent`

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::LoadedFolder;
use bevy::log::tracing_subscriber::fmt;
use bevy::log::{BoxedFmtLayer, LogPlugin};
use bevy::prelude::*;
use bevy_fluent::prelude::*;
use ch02_workbench::cell::Arg;
use ch02_workbench::i18n;
use fluent_bundle::FluentResource;
use fluent_content::{Content, Request};
use unic_langid::LanguageIdentifier;

fn main() {
    App::new()
        .add_plugins((
            MinimalPlugins,
            LogPlugin {
                filter: "warn".into(),
                fmt_layer: plain_log,
                ..default()
            },
            AssetPlugin::default(),
            // ANCHOR: plugin
            // `bevy_fluent`'s two loaders: `.ftl` files, and the manifests
            // (`.ftl.ron` or `.ftl.yml`) that make a bundle of them.
            FluentPlugin,
            // ANCHOR_END: plugin
        ))
        .insert_resource(Locale::new(id("de-CH")).with_default(id("en")))
        .add_systems(Startup, load_folder)
        .add_systems(Update, compare_when_loaded)
        .run();
}

/// Log lines without time stamps and colors, on standard output.
fn plain_log(_: &mut App) -> Option<BoxedFmtLayer> {
    let layer = fmt::Layer::default()
        .without_time()
        .with_ansi(false)
        .with_writer(std::io::stdout);
    Some(Box::new(layer))
}

fn id(text: &str) -> LanguageIdentifier {
    text.parse().expect("a valid language id")
}

#[derive(Resource)]
struct Translations(Handle<LoadedFolder>);

// ANCHOR: load
fn load_folder(mut commands: Commands, asset_server: Res<AssetServer>) {
    // Every file under `assets/i18n/`: the two `.ftl` files and the two
    // manifests, `en/workbench.ftl.ron` and `de/workbench.ftl.ron`.
    commands.insert_resource(Translations(asset_server.load_folder("i18n")));
}
// ANCHOR_END: load

/// The chapter's localization, with the German file as the workbench's
/// asset loader would have handed it over.
fn chapter_localization(requested: &str) -> i18n::Localization {
    let german = include_str!("../assets/i18n/de/workbench.ftl").to_owned();
    let german = FluentResource::try_new(german).expect("the German texts parse");
    let files = HashMap::from([("de".to_owned(), Arc::new(german))]);
    i18n::Localization::new(requested, &files)
}

fn compare_when_loaded(
    folder: Res<Translations>,
    asset_server: Res<AssetServer>,
    mut params: ParamSet<(ResMut<Locale>, LocalizationBuilder)>,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    *frame += 1;
    let state = asset_server.load_state(&folder.0);
    if *frame == 1 {
        // The workbench's German is an asset too; until it has loaded, the
        // chapter's localization has the English compiled into it.
        let before = i18n::Localization::new("de", &HashMap::new());
        println!("first frame, German requested:");
        println!(
            "  the chapter's Localization: {:?} ({})",
            before.text("menu-file"),
            before.language()
        );
        println!("  bevy_fluent's folder: {state:?}, no text");
    }
    if state.is_failed() {
        println!("the folder failed to load");
        exit.write(AppExit::error());
        return;
    }
    if !state.is_loaded() {
        return;
    }
    println!("folder loaded in frame {}", *frame);

    // ANCHOR: chains
    println!("\nrequested  bevy_fluent's chain  the chapter's language");
    for requested in ["de-CH", "de", "fr", "en-XA"] {
        *params.p0() = Locale::new(id(requested)).with_default(id("en"));
        let localization = params.p1().build(&folder.0);
        let chain: Vec<String> =
            localization.locales().map(ToString::to_string).collect();
        let chapter = chapter_localization(requested);
        println!(
            "{requested:<10} {:<20} {}",
            chain.join(", "),
            chapter.language()
        );
    }
    // ANCHOR_END: chains

    *params.p0() = Locale::new(id("de")).with_default(id("en"));
    let fluent = params.p1().build(&folder.0);
    let chapter = chapter_localization("de");

    // ANCHOR: messages
    // The chapter's arguments are `fluent_bundle::FluentArgs` (0.16);
    // `bevy_fluent`'s are `fluent::FluentArgs`, from `fluent-bundle` 0.15.
    let mut args = fluent::FluentArgs::new();
    args.set("count", 3);
    let blocked = fluent.content(Request::new("status-blocked").args(&args));
    let mut args = fluent::FluentArgs::new();
    args.set("value", chapter.number(21.456, 1));
    args.set("limit", chapter.number(20.0, 1));
    args.set("unit", "°C");
    let alarm = fluent.content(Request::new("alarm-high").args(&args));
    // ANCHOR_END: messages
    let count = chapter.args(&[("count", Arg::Number(3.0))]);
    let alarm_args = chapter.args(&[
        ("value", Arg::Text(chapter.number(21.456, 1))),
        ("limit", Arg::Text(chapter.number(20.0, 1))),
        ("unit", Arg::Text("°C".to_owned())),
    ]);
    println!("\nin German   bevy_fluent / the chapter");
    println!("menu-file   {:?}", fluent.content("menu-file"));
    println!("            {:?}", chapter.text("menu-file"));
    println!("status      {blocked:?}");
    println!(
        "            {:?}",
        chapter.text_with("status-blocked", &count)
    );
    println!("alarm-high  {alarm:?}");
    println!(
        "            {:?}",
        chapter.text_with("alarm-high", &alarm_args)
    );
    println!("missing     {:?}", fluent.content("no-such-message"));
    println!("            {:?}", chapter.text("no-such-message"));

    // ANCHOR: strings
    // Requests as strings: "id.attribute?name=value&name=value". The first
    // dot anywhere ends the id, so a decimal point in a value breaks it.
    println!("\nrequests as strings, in German:");
    for request in [
        "status-blocked?count=3",
        "alarm-high?value=21,5&limit=20,0&unit=°C",
        "alarm-high?value=21.5&limit=20.0&unit=°C",
    ] {
        println!("  {request:<42} {:?}", fluent.content(request));
    }
    // ANCHOR_END: strings
    exit.write(AppExit::Success);
}
