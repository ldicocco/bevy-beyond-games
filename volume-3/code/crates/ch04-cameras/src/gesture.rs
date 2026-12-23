//! Contacts turned into camera gestures.
//!
//! A contact is a finger on the screen, or the mouse while a button is held.
//! The recognizer sees the contacts that are down in each frame and decides
//! what they mean: nothing yet, a tap, an orbit, or a pan with a pinch. It
//! knows nothing about Bevy's input types or cameras, so it can be tested
//! with plain lists of positions.

use bevy::ecs::message::Message;
use bevy::math::Vec2;

// ANCHOR: contact
/// One finger, or the mouse with a button held, in logical window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub id: u64,
    pub position: Vec2,
}

/// The two motions a gesture drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GestureKind {
    /// One finger, or the primary mouse button.
    Orbit,
    /// Two fingers, or the secondary mouse button: the midpoint pans, the
    /// change in the fingers' distance zooms.
    PanZoom,
}

#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub enum GestureEvent {
    /// A press became a gesture, at a contact or the midpoint of two.
    Begin {
        kind: GestureKind,
        at: Vec2,
    },
    /// The movement since the last frame, of the contact or the midpoint,
    /// and the ratio of the fingers' distance now to the last frame's.
    Move {
        delta: Vec2,
        spread: f32,
    },
    End,
    /// A press that ended without moving: one contact, never beyond the slop.
    Tap {
        at: Vec2,
    },
}
// ANCHOR_END: contact

// ANCHOR: state
enum State {
    /// Nothing is down.
    Idle,
    /// Contacts are down, and none has moved beyond the slop yet.
    Pending(Press),
    Orbit {
        id: u64,
        last: Vec2,
    },
    /// One id for a mouse pan, two for a pinch.
    PanZoom {
        ids: Vec<u64>,
        last_mid: Vec2,
        last_spread: f32,
    },
    /// The gesture ended or was refused: wait until every contact is up.
    Done,
}

/// A press that is not a gesture yet.
struct Press {
    /// Where each contact landed, in the order they arrived.
    start: Vec<Contact>,
    last: Vec<Contact>,
    /// The most contacts that were down at once.
    most: usize,
}
// ANCHOR_END: state

pub struct GestureRecognizer {
    state: State,
    /// How far a contact must move, in logical pixels, before a press
    /// becomes a gesture.
    pub slop: f32,
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self {
            state: State::Idle,
            slop: 6.0,
        }
    }
}

impl GestureRecognizer {
    /// True while a gesture drives a camera.
    pub fn is_active(&self) -> bool {
        matches!(self.state, State::Orbit { .. } | State::PanZoom { .. })
    }

    // ANCHOR: update
    /// Feeds one frame of contacts. `pan` makes a single contact pan instead
    /// of orbit (the secondary mouse button). `accept` is asked once per
    /// press, when it is about to become a gesture: whether a gesture at
    /// this position belongs to the camera, or to someone else, such as the
    /// UI.
    pub fn update(
        &mut self,
        contacts: &[Contact],
        pan: bool,
        accept: impl FnOnce(Vec2) -> bool,
        events: &mut Vec<GestureEvent>,
    ) {
        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = match state {
            State::Idle if contacts.is_empty() => State::Idle,
            // A press is judged from its second frame on, when the UI has
            // seen it once.
            State::Idle => State::Pending(Press {
                start: contacts.to_vec(),
                last: contacts.to_vec(),
                most: contacts.len(),
            }),
            State::Pending(press) => self.pending(press, contacts, pan, accept, events),
            State::Orbit { id, last } => {
                let other = contacts.iter().find(|c| c.id != id);
                match (find(contacts, id), other) {
                    (None, _) => end(contacts, events),
                    // A second finger turns the orbit into a pan with a pinch.
                    (Some(position), Some(other)) => {
                        events.push(GestureEvent::End);
                        let ids = vec![id, other.id];
                        let positions = [position, other.position];
                        begin(GestureKind::PanZoom, ids, &positions, events)
                    }
                    (Some(position), None) => {
                        events.push(GestureEvent::Move {
                            delta: position - last,
                            spread: 1.0,
                        });
                        State::Orbit { id, last: position }
                    }
                }
            }
            State::PanZoom {
                ids,
                last_mid,
                last_spread,
            } => match positions(contacts, &ids) {
                // A finger lifted: the gesture is over, and the other
                // fingers do nothing until they are lifted too.
                None => end(contacts, events),
                Some(positions) => {
                    let (mid, spread) = mid_and_spread(&positions);
                    events.push(GestureEvent::Move {
                        delta: mid - last_mid,
                        spread: if ids.len() == 2 {
                            spread / last_spread
                        } else {
                            1.0
                        },
                    });
                    State::PanZoom {
                        ids,
                        last_mid: mid,
                        last_spread: spread,
                    }
                }
            },
            State::Done if contacts.is_empty() => State::Idle,
            State::Done => State::Done,
        };
    }
    // ANCHOR_END: update

    // ANCHOR: pending
    fn pending(
        &self,
        mut press: Press,
        contacts: &[Contact],
        pan: bool,
        accept: impl FnOnce(Vec2) -> bool,
        events: &mut Vec<GestureEvent>,
    ) -> State {
        if contacts.is_empty() {
            // Released without moving: a tap, if it was one finger.
            if press.most == 1 {
                events.push(GestureEvent::Tap {
                    at: press.last[0].position,
                });
            }
            return State::Idle;
        }
        // A finger that arrives later starts where it lands.
        for contact in contacts {
            if find(&press.start, contact.id).is_none() {
                press.start.push(*contact);
            }
        }
        // The first two contacts still down, in the order they arrived.
        let ids: Vec<u64> = press
            .start
            .iter()
            .map(|s| s.id)
            .filter(|id| find(contacts, *id).is_some())
            .take(2)
            .collect();
        let now = positions(contacts, &ids).unwrap();
        let then = positions(&press.start, &ids).unwrap();
        let moved = now
            .iter()
            .zip(&then)
            .any(|(n, t)| n.distance(*t) > self.slop);
        let pinched =
            (mid_and_spread(&now).1 - mid_and_spread(&then).1).abs() > self.slop;
        if !(moved || pinched) {
            press.last = contacts.to_vec();
            press.most = press.most.max(contacts.len());
            return State::Pending(press);
        }
        let kind = if ids.len() == 2 || pan {
            GestureKind::PanZoom
        } else {
            GestureKind::Orbit
        };
        if accept(mid_and_spread(&now).0) {
            begin(kind, ids, &now, events)
        } else {
            State::Done
        }
    }
    // ANCHOR_END: pending

    /// The system took the contacts away (a call, a system gesture): end the
    /// gesture, and do not count the press as a tap.
    pub fn cancel(&mut self, events: &mut Vec<GestureEvent>) {
        if self.is_active() {
            events.push(GestureEvent::End);
        }
        self.state = State::Done;
    }
}

fn find(contacts: &[Contact], id: u64) -> Option<Vec2> {
    contacts.iter().find(|c| c.id == id).map(|c| c.position)
}

/// The positions of the contacts with these ids, if all of them are down.
fn positions(contacts: &[Contact], ids: &[u64]) -> Option<Vec<Vec2>> {
    ids.iter().map(|id| find(contacts, *id)).collect()
}

/// The midpoint of the positions and, for two, their distance.
fn mid_and_spread(positions: &[Vec2]) -> (Vec2, f32) {
    match positions {
        [a, b, ..] => (a.midpoint(*b), a.distance(*b)),
        [a] => (*a, 0.0),
        [] => (Vec2::ZERO, 0.0),
    }
}

/// Starts a gesture of the contacts with these ids, which are now at
/// `positions`.
fn begin(
    kind: GestureKind,
    ids: Vec<u64>,
    positions: &[Vec2],
    events: &mut Vec<GestureEvent>,
) -> State {
    let (at, spread) = mid_and_spread(positions);
    events.push(GestureEvent::Begin { kind, at });
    match kind {
        GestureKind::Orbit => State::Orbit {
            id: ids[0],
            last: at,
        },
        GestureKind::PanZoom => State::PanZoom {
            ids,
            last_mid: at,
            last_spread: spread,
        },
    }
}

fn end(contacts: &[Contact], events: &mut Vec<GestureEvent>) -> State {
    events.push(GestureEvent::End);
    if contacts.is_empty() {
        State::Idle
    } else {
        State::Done
    }
}
