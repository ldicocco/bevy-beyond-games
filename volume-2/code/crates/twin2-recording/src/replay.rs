//! Replaying what a recording knows beyond samples: the states of the links
//! that fed the recorded signals.
//!
//! The signal layer judges a reading by its source's `LinkStatus`
//! (uncertain while the link reconnects, bad once it is lost). A replay
//! source has no link, so by default a replayed outage shows only as
//! silence. A [`LinkReplay`] on the replay source's entity gives it the
//! recorded link's status, updated at the recorded moments, so the replay
//! shows the same "reconnecting" and "lost" that the operator saw.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use bevy::prelude::*;
use twin2_io::{LinkStateChanged, LinkStatus};
use twin2_signals::SignalSchedule;
use twin2_signals::prelude::*;

use crate::RecordingError;
use crate::format::LinkEvent;
use crate::reader::{McapRecording, Selection};

// ANCHOR: link_replay
/// On a `ReplaySource` entity: the recorded states of one link, applied to
/// the entity's `LinkStatus` as the replay reaches them.
#[derive(Component, Debug)]
#[require(LinkStatus)]
pub struct LinkReplay {
    pub link: String,
    events: VecDeque<LinkEvent>,
}
// ANCHOR_END: link_replay

impl LinkReplay {
    /// The states of `link` in the selection, starting with the state it
    /// was in at the selection's start.
    pub fn from_recording(
        recording: &McapRecording,
        link: &str,
        selection: &Selection,
    ) -> Result<Self, RecordingError> {
        let mine =
            |events: Vec<LinkEvent>| events.into_iter().filter(|e| e.link == link);
        let mut events = VecDeque::new();
        if let Some(from) = selection.from_s {
            let before = Selection {
                to_s: Some(from),
                ..Selection::all()
            };
            events.extend(mine(recording.link_events(&before)?).next_back());
        }
        events.extend(mine(recording.link_events(selection)?));
        Ok(Self {
            link: link.to_string(),
            events,
        })
    }
}

// ANCHOR: replay_links
/// `Acquire`: sets each replayed link's status when the replay reaches the
/// recorded change, before the layer judges the step's readings.
fn replay_links(
    clock: Res<SignalClock>,
    mut replays: Query<(Entity, &ReplaySource, &mut LinkReplay, &mut LinkStatus)>,
    mut commands: Commands,
) {
    for (entity, source, mut replay, mut status) in &mut replays {
        let until = clock.now_s - source.offset_s + 1e-9;
        while let Some(event) = replay.events.front().filter(|e| e.at_s <= until) {
            let event = event.clone();
            replay.events.pop_front();
            let from = status.state;
            status.state = event.to.0;
            status.attempt = event.attempt;
            status.reason = event.reason.clone();
            if from != event.to.0 {
                commands.trigger(LinkStateChanged {
                    entity,
                    from,
                    to: event.to.0,
                    attempt: event.attempt,
                    reason: event.reason,
                    at: SystemTime::UNIX_EPOCH + Duration::from_secs_f64(event.at_s),
                });
            }
        }
    }
}
// ANCHOR_END: replay_links

/// Replays recorded link states on replay sources that carry a
/// [`LinkReplay`]. Add it after `SignalsPlugin` and `ReplaySourcePlugin`.
pub struct LinkReplayPlugin;

impl Plugin for LinkReplayPlugin {
    fn build(&self, app: &mut App) {
        let schedule = app
            .world()
            .get_resource::<SignalSchedule>()
            .expect("add SignalsPlugin before LinkReplayPlugin")
            .0;
        app.add_systems(schedule, replay_links.in_set(SignalSystems::Acquire));
    }
}
