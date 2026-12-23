//! What a machine's highlight must show, and where it comes from: hover
//! from picking, selection from the user, status and alarms from the model.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;

// ANCHOR: state
/// A machine: what hovering, selection and alarms are about. Its parts are
/// its descendants. Picking hits a part; `Hovered`, from `bevy_picking`, is
/// true while the pointer is over the machine or any of its descendants.
#[derive(Component, Debug, Default)]
#[require(Hovered, Highlight, Status, Transform, Visibility)]
pub struct Machine;

/// What the model says the machine is doing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Running,
    Idle,
    Blocked,
    Down,
}

/// Selected by the user: a marker on the machine's entity, as in Volume 1,
/// Chapter 22, which every view can read.
#[derive(Component, Debug, Default)]
pub struct Selected;

/// An alarm raised by the model or the signal layer (Volume 2, Chapter 6).
/// It asks for attention until someone acknowledges it.
#[derive(Component, Clone, Debug)]
pub struct Alarm {
    pub text: String,
    pub acknowledged: bool,
}
// ANCHOR_END: state

// ANCHOR: highlight
/// What a machine's highlight shows, derived from the state above. The
/// views read this one component instead of four sources, and change
/// detection on it tells them when to redraw.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Highlight {
    pub hovered: bool,
    pub selected: bool,
    pub alarm: AlarmMark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlarmMark {
    #[default]
    None,
    Active,
    Acknowledged,
}

/// For a view with one channel, such as a tint or an outline: the state
/// that wins. The order of the variants is the order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Hover,
    Selected,
    Alarm,
}

impl Highlight {
    pub fn of(hovered: bool, selected: bool, alarm: Option<&Alarm>) -> Self {
        let alarm = match alarm {
            None => AlarmMark::None,
            Some(a) if a.acknowledged => AlarmMark::Acknowledged,
            Some(_) => AlarmMark::Active,
        };
        Self {
            hovered,
            selected,
            alarm,
        }
    }

    /// Alarm over selection over hover. An acknowledged alarm no longer
    /// claims a shared channel; its own marker still shows it.
    pub fn strongest(&self) -> Option<Level> {
        if self.alarm == AlarmMark::Active {
            Some(Level::Alarm)
        } else if self.selected {
            Some(Level::Selected)
        } else if self.hovered {
            Some(Level::Hover)
        } else {
            None
        }
    }
}
// ANCHOR_END: highlight

// ANCHOR: derive
/// Derives every machine's highlight, every frame, and writes it only when
/// it differs. A `Changed` filter would miss removals: a machine whose
/// `Selected` or `Alarm` was just removed has no changed component left
/// for a query to find.
#[allow(clippy::type_complexity)]
pub fn derive_highlights(
    mut machines: Query<
        (&Hovered, Has<Selected>, Option<&Alarm>, &mut Highlight),
        With<Machine>,
    >,
) {
    for (hovered, selected, alarm, mut highlight) in &mut machines {
        highlight.set_if_neq(Highlight::of(hovered.get(), selected, alarm));
    }
}
// ANCHOR_END: derive

/// Orders the views after the derivation.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct HighlightSystems;

/// Derives every machine's `Highlight` in `Update`, before the views.
pub struct HighlightPlugin;

impl Plugin for HighlightPlugin {
    fn build(&self, app: &mut App) {
        // `Hovered` changes in `PreUpdate`, where picking runs; selection
        // changes there too, in the observers of pointer events.
        app.add_systems(Update, derive_highlights.before(HighlightSystems));
    }
}
