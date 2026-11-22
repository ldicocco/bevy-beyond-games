//! The view configuration: Volume 3's settings for the 3D view, in a file
//! next to Volume 2's line files, which stay as released (Chapter 7).
//!
//! It names a model per station type and gives the line's stations their
//! types, the materials of models without their own, and the light of the
//! presentation look (Chapter 13): the site, where north is on the hall's
//! floor, the time, and the quality; and the flows at the stations
//! (Chapter 12). A station without a model stays a box.

use std::collections::BTreeMap;

use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, AssetPath, LoadContext};
use bevy::prelude::*;
use serde::Deserialize;

use crate::cad::CadModel;

// ANCHOR: config
/// The file, as written.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ViewConfig {
    /// A model per station type: `mill = { file = "models/mill.obj" }`.
    #[serde(default)]
    pub models: BTreeMap<String, ModelEntry>,
    /// The type of each station of the line, by the station's name.
    #[serde(default)]
    pub stations: BTreeMap<String, String>,
    /// Materials by name, for the parts of models that bring none (STL).
    #[serde(default)]
    pub materials: BTreeMap<String, MaterialEntry>,
    #[serde(default)]
    pub lighting: Lighting,
    /// Flows by station type, in builds with `particles` (Chapter 12).
    #[serde(default)]
    pub flows: BTreeMap<String, FlowEntry>,
    /// An SVG symbol per station type, for the schematic (Chapter 9):
    /// `saw = "../symbols/saw.svg"`, relative to this file's folder.
    #[serde(default)]
    pub symbols: BTreeMap<String, String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    /// Relative to the view configuration's own folder.
    pub file: String,
    /// The material, from `[materials]`, of parts without their own.
    pub material: Option<String>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MaterialEntry {
    /// sRGB, as `#rrggbb`.
    pub color: String,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub metallic: f32,
}

fn default_roughness() -> f32 {
    0.5
}
// ANCHOR_END: config

// ANCHOR: flows
/// A flow at every station of a type (Chapter 12). Illustrative: nobody
/// computed it, and the view says so.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FlowEntry {
    pub kind: FlowKind,
    /// Where it leaves the model, in the model file's units and axes.
    pub at: [f32; 3],
    /// The station's signal that switches it on, by suffix: `busy` is
    /// `mill.busy` at the Mill.
    #[serde(default = "default_active")]
    pub active: String,
    /// A signal of the station that sets its strength.
    pub scale: Option<FlowScale>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FlowKind {
    /// A jet down, which falls.
    Coolant,
    /// A plume up, which rises, slows and spreads.
    Vapor,
}

/// No flow while the signal reads `zero` or less, the full flow from
/// `full` on, and in proportion between.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FlowScale {
    pub signal: String,
    #[serde(default)]
    pub zero: f64,
    pub full: f64,
}

fn default_active() -> String {
    "busy".into()
}
// ANCHOR_END: flows

// ANCHOR: lighting
/// The presentation look's light (Chapter 13).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Lighting {
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    /// Geographic north on the hall's floor, in degrees clockwise from the
    /// hall's -z axis, seen from above. With 0, the line runs from west to
    /// east along x.
    pub north_deg: f32,
    /// `now`, or a moment in UTC: `2026-06-21T08:30Z`.
    pub time: String,
    /// `low`, `medium` or `high`.
    pub quality: String,
}

impl Default for Lighting {
    fn default() -> Self {
        // Chapter 11's and Chapter 13's site, the center of Munich, on the
        // morning of midsummer.
        Self {
            latitude_deg: 48.14,
            longitude_deg: 11.58,
            north_deg: 0.0,
            time: "2026-06-21T08:30Z".into(),
            quality: "medium".into(),
        }
    }
}
// ANCHOR_END: lighting

impl MaterialEntry {
    pub fn material(&self) -> Result<StandardMaterial, String> {
        let color =
            Srgba::hex(&self.color).map_err(|e| format!("{}: {e}", self.color))?;
        Ok(StandardMaterial {
            base_color: color.into(),
            perceptual_roughness: self.roughness,
            metallic: self.metallic,
            ..default()
        })
    }
}

/// The loaded view configuration: the file, its models as dependencies,
/// and its materials as assets.
#[derive(Asset, TypePath, Debug)]
pub struct TwinViewConfig {
    pub config: ViewConfig,
    pub models: BTreeMap<String, Handle<CadModel>>,
    pub materials: BTreeMap<String, Handle<StandardMaterial>>,
    /// The symbols' paths, resolved against the configuration's folder and
    /// source. Not loaded here: the schematic loads them with its settings.
    pub symbols: BTreeMap<String, AssetPath<'static>>,
}

impl TwinViewConfig {
    /// The model of a station, if its type has one.
    pub fn model_of(&self, station: &str) -> Option<&Handle<CadModel>> {
        self.models.get(self.config.stations.get(station)?)
    }

    /// The material for the parts of a station's model that have none.
    pub fn material_of(&self, station: &str) -> Option<&Handle<StandardMaterial>> {
        let kind = self.config.stations.get(station)?;
        let name = self.config.models.get(kind)?.material.as_ref()?;
        self.materials.get(name)
    }

    /// The flow of a station, if its type has one.
    pub fn flow_of(&self, station: &str) -> Option<&FlowEntry> {
        self.config.flows.get(self.config.stations.get(station)?)
    }

    /// The symbol of a station, if its type has one.
    pub fn symbol_of(&self, station: &str) -> Option<&AssetPath<'static>> {
        self.symbols.get(self.config.stations.get(station)?)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ViewConfigError {
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid view configuration: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("{0}")]
    Invalid(String),
}

// ANCHOR: loader
/// Loads `*.view.toml`. Each model file is a dependency, resolved against
/// the configuration's folder and source, so the configuration counts as
/// loaded only with its models.
#[derive(Default, TypePath)]
pub struct ViewConfigLoader;

impl AssetLoader for ViewConfigLoader {
    type Asset = TwinViewConfig;
    type Settings = ();
    type Error = ViewConfigError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<TwinViewConfig, ViewConfigError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let text = String::from_utf8(bytes)
            .map_err(|_| ViewConfigError::Invalid("not UTF-8 text".into()))?;
        let config: ViewConfig = toml::from_str(&text)?;
        for (station, kind) in &config.stations {
            if !config.models.contains_key(kind) {
                return Err(ViewConfigError::Invalid(format!(
                    "station {station}: no model of type `{kind}` in [models]"
                )));
            }
        }
        let mut models = BTreeMap::new();
        for (kind, entry) in &config.models {
            let path =
                load_context
                    .path()
                    .resolve_embed_str(&entry.file)
                    .map_err(|e| {
                        ViewConfigError::Invalid(format!("{}: {e}", entry.file))
                    })?;
            models.insert(kind.clone(), load_context.load(path));
            if let Some(material) = &entry.material
                && !config.materials.contains_key(material)
            {
                return Err(ViewConfigError::Invalid(format!(
                    "model {kind}: no material `{material}` in [materials]"
                )));
            }
        }
        for (kind, flow) in &config.flows {
            if !config.models.contains_key(kind) {
                return Err(ViewConfigError::Invalid(format!(
                    "flow {kind}: no model of type `{kind}` in [models]"
                )));
            }
            if let Some(scale) = &flow.scale
                && scale.full <= scale.zero
            {
                return Err(ViewConfigError::Invalid(format!(
                    "flow {kind}: `full` must be above `zero`"
                )));
            }
        }
        let mut symbols = BTreeMap::new();
        for (kind, file) in &config.symbols {
            let path = load_context
                .path()
                .resolve_embed_str(file)
                .map_err(|e| ViewConfigError::Invalid(format!("{file}: {e}")))?;
            symbols.insert(kind.clone(), path.into_owned());
        }
        let mut materials = BTreeMap::new();
        for (name, entry) in &config.materials {
            let material = entry.material().map_err(ViewConfigError::Invalid)?;
            let handle =
                load_context.add_labeled_asset(format!("Material/{name}"), material);
            materials.insert(name.clone(), handle);
        }
        Ok(TwinViewConfig {
            config,
            models,
            materials,
            symbols,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["view.toml"]
    }
}
// ANCHOR_END: loader

/// Which view configuration to load: a path in the asset sources, such as
/// `twin3://views/line1.view.toml`.
#[derive(Resource, Clone, Debug)]
pub struct ViewConfigPath(pub String);

/// The view configuration of this app, once its loading started.
#[derive(Resource, Clone, Debug)]
pub struct TwinView(pub Handle<TwinViewConfig>);

pub struct ViewConfigPlugin;

impl Plugin for ViewConfigPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<TwinViewConfig>()
            .init_asset_loader::<ViewConfigLoader>()
            .add_systems(Startup, load_view_config);
    }
}

fn load_view_config(
    path: Option<Res<ViewConfigPath>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
) {
    if let Some(path) = path {
        commands.insert_resource(TwinView(asset_server.load(path.0.clone())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::looks::Quality;

    const LINE_1: &str = include_str!("../assets/views/line1.view.toml");

    #[test]
    fn line_1_names_a_model_and_its_light_for_every_station() {
        let config: ViewConfig = toml::from_str(LINE_1).unwrap();
        assert_eq!(config.stations.len(), 5);
        for (station, kind) in &config.stations {
            assert!(config.models.contains_key(kind), "{station}");
        }
        for (kind, entry) in &config.models {
            if let Some(material) = &entry.material {
                assert!(config.materials.contains_key(material), "{kind}");
            }
        }
        assert_eq!(config.symbols.len(), config.models.len());
        // The file spells out the default light: Munich, midsummer morning.
        assert_eq!(config.lighting, Lighting::default());
        assert_eq!(
            Quality::parse(&config.lighting.quality),
            Some(Quality::Medium)
        );

        let stainless = config.materials["stainless"].material().unwrap();
        let steel = Color::from(Srgba::hex("B4B8BC").unwrap());
        assert_eq!(stainless.base_color, steel);
        assert_eq!(stainless.perceptual_roughness, 0.3);
        assert_eq!(stainless.metallic, 1.0);
    }

    #[test]
    fn omitted_settings_take_their_defaults_and_typos_are_refused() {
        let config: ViewConfig = toml::from_str(
            r##"
            [materials]
            paint = { color = "#C9CCC4" }

            [flows.mill]
            kind = "coolant"
            at = [0.0, 0.0, 1.0]
            scale = { signal = "spindle_speed", full = 100.0 }

            [lighting]
            quality = "high"
            "##,
        )
        .unwrap();
        let paint = &config.materials["paint"];
        assert_eq!((paint.roughness, paint.metallic), (0.5, 0.0));
        let mill = &config.flows["mill"];
        assert_eq!(mill.active, "busy");
        assert_eq!(mill.scale.as_ref().unwrap().zero, 0.0);
        assert_eq!(config.lighting.quality, "high");
        assert_eq!(config.lighting.time, Lighting::default().time);

        for typo in [
            "[models]\nsaw = { file = \"saw.stl\", colour = \"red\" }",
            "[lightning]\nquality = \"low\"",
            "[flows.mill]\nkind = \"smoke\"\nat = [0.0, 0.0, 0.0]",
        ] {
            assert!(toml::from_str::<ViewConfig>(typo).is_err(), "{typo}");
        }
        let grey = MaterialEntry {
            color: "#C9CCZZ".into(),
            roughness: 0.5,
            metallic: 0.0,
        };
        assert!(grey.material().unwrap_err().starts_with("#C9CCZZ: "));
    }

    #[test]
    fn a_station_finds_its_model_material_flow_and_symbol_by_its_type() {
        let config: ViewConfig = toml::from_str(LINE_1).unwrap();
        let mut models = Assets::<CadModel>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let model = |models: &mut Assets<CadModel>| {
            models.add(CadModel {
                parts: Vec::new(),
                settings: default(),
                min: Vec3::ZERO,
                max: Vec3::ONE,
            })
        };
        let view = TwinViewConfig {
            models: config
                .models
                .keys()
                .map(|kind| (kind.clone(), model(&mut models)))
                .collect(),
            materials: config
                .materials
                .keys()
                .map(|name| (name.clone(), materials.add(StandardMaterial::default())))
                .collect(),
            symbols: config
                .symbols
                .iter()
                .map(|(kind, file)| (kind.clone(), AssetPath::from(file.clone())))
                .collect(),
            config,
        };
        assert_eq!(view.model_of("Drill"), view.models.get("drill"));
        assert!(view.model_of("Drill") != view.model_of("Mill"));
        assert_eq!(view.material_of("Saw"), view.materials.get("paint"));
        assert_eq!(view.material_of("Wash"), view.materials.get("stainless"));
        // The Mill's model brings its own materials.
        assert_eq!(view.material_of("Mill"), None);
        assert_eq!(
            view.flow_of("Mill").map(|f| f.kind),
            Some(FlowKind::Coolant)
        );
        assert_eq!(view.flow_of("Wash").map(|f| f.kind), Some(FlowKind::Vapor));
        assert!(view.flow_of("Saw").is_none());
        assert_eq!(view.symbol_of("Inspect"), view.symbols.get("inspect"));
        for lookup in [
            view.model_of("Press").is_some(),
            view.material_of("Press").is_some(),
            view.flow_of("Press").is_some(),
            view.symbol_of("Press").is_some(),
        ] {
            assert!(!lookup);
        }
    }
}
