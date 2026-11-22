//! Contacts turned into camera gestures: Chapter 4's recognizer, unchanged.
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
            State::Orbit { id, last } => match find(contacts, id) {
                None => end(contacts, events),
                // A second finger turns the orbit into a pan with a pinch.
                Some(_) if contacts.len() > 1 => {
                    events.push(GestureEvent::End);
                    let other = contacts.iter().find(|c| c.id != id).unwrap().id;
                    begin(GestureKind::PanZoom, vec![id, other], contacts, events)
                }
                Some(position) => {
                    events.push(GestureEvent::Move {
                        delta: position - last,
                        spread: 1.0,
                    });
                    State::Orbit { id, last: position }
                }
            },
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
            begin(kind, ids, contacts, events)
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

fn begin(
    kind: GestureKind,
    ids: Vec<u64>,
    contacts: &[Contact],
    events: &mut Vec<GestureEvent>,
) -> State {
    let (at, spread) = mid_and_spread(&positions(contacts, &ids).unwrap());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u64, x: f32, y: f32) -> Contact {
        Contact {
            id,
            position: Vec2::new(x, y),
        }
    }

    /// Feeds frames of contacts, accepting every gesture, and returns the
    /// events of each frame.
    fn feed(
        recognizer: &mut GestureRecognizer,
        frames: &[&[Contact]],
    ) -> Vec<Vec<GestureEvent>> {
        frames
            .iter()
            .map(|contacts| {
                let mut events = Vec::new();
                recognizer.update(contacts, false, |_| true, &mut events);
                events
            })
            .collect()
    }

    #[test]
    fn a_press_without_moving_is_a_tap() {
        let mut gestures = GestureRecognizer::default();
        let frames = feed(
            &mut gestures,
            &[&[at(1, 100.0, 50.0)], &[at(1, 103.0, 52.0)], &[]],
        );
        assert_eq!(frames[0], []);
        assert_eq!(frames[1], []);
        assert_eq!(
            frames[2],
            [GestureEvent::Tap {
                at: Vec2::new(103.0, 52.0)
            }]
        );
        assert!(!gestures.is_active());
    }

    #[test]
    fn one_contact_beyond_the_slop_orbits_until_it_lifts() {
        let mut gestures = GestureRecognizer::default();
        let frames = feed(
            &mut gestures,
            &[
                &[at(1, 100.0, 50.0)],
                &[at(1, 110.0, 50.0)],
                &[at(1, 115.0, 48.0)],
            ],
        );
        assert_eq!(
            frames[1],
            [GestureEvent::Begin {
                kind: GestureKind::Orbit,
                at: Vec2::new(110.0, 50.0)
            }]
        );
        assert_eq!(
            frames[2],
            [GestureEvent::Move {
                delta: Vec2::new(5.0, -2.0),
                spread: 1.0
            }]
        );
        assert!(gestures.is_active());
        assert_eq!(feed(&mut gestures, &[&[]]), [[GestureEvent::End]]);
        assert!(!gestures.is_active());
    }

    #[test]
    fn two_fingers_pan_from_their_midpoint_and_pinch_by_their_distance() {
        let mut gestures = GestureRecognizer::default();
        let frames = feed(
            &mut gestures,
            &[
                &[at(1, 0.0, 0.0), at(2, 100.0, 0.0)],
                &[at(1, 0.0, 0.0), at(2, 120.0, 0.0)],
                &[at(1, 0.0, 0.0), at(2, 240.0, 0.0)],
                &[at(1, 0.0, 0.0)],
            ],
        );
        assert_eq!(
            frames[1],
            [GestureEvent::Begin {
                kind: GestureKind::PanZoom,
                at: Vec2::new(60.0, 0.0)
            }]
        );
        assert_eq!(
            frames[2],
            [GestureEvent::Move {
                delta: Vec2::new(60.0, 0.0),
                spread: 2.0
            }]
        );
        // A finger lifted ends the gesture; the other does nothing more,
        // and lifting it is no tap.
        assert_eq!(frames[3], [GestureEvent::End]);
        let frames = feed(&mut gestures, &[&[at(1, 50.0, 0.0)], &[]]);
        assert_eq!(frames, [[], []]);
    }

    #[test]
    fn a_second_finger_turns_an_orbit_into_a_pan() {
        let mut gestures = GestureRecognizer::default();
        let frames = feed(
            &mut gestures,
            &[
                &[at(1, 0.0, 0.0)],
                &[at(1, 10.0, 0.0)],
                &[at(1, 10.0, 0.0), at(2, 30.0, 0.0)],
            ],
        );
        assert_eq!(
            frames[2],
            [
                GestureEvent::End,
                GestureEvent::Begin {
                    kind: GestureKind::PanZoom,
                    at: Vec2::new(20.0, 0.0)
                }
            ]
        );
    }

    #[test]
    fn the_secondary_button_pans_and_a_refused_press_does_nothing() {
        let mut gestures = GestureRecognizer::default();
        let mut events = Vec::new();
        for contacts in [[at(9, 0.0, 0.0)], [at(9, 0.0, 20.0)]] {
            gestures.update(&contacts, true, |_| true, &mut events);
        }
        assert_eq!(
            events,
            [GestureEvent::Begin {
                kind: GestureKind::PanZoom,
                at: Vec2::new(0.0, 20.0)
            }]
        );

        // The user interface keeps this one: no gesture, and no tap when
        // the contact lifts.
        let mut gestures = GestureRecognizer::default();
        let mut events = Vec::new();
        let mut asked = Vec::new();
        for contacts in [&[at(1, 0.0, 0.0)][..], &[at(1, 30.0, 0.0)], &[]] {
            gestures.update(
                contacts,
                false,
                |at| {
                    asked.push(at);
                    false
                },
                &mut events,
            );
        }
        assert_eq!(events, []);
        assert_eq!(asked, [Vec2::new(30.0, 0.0)]);
    }

    #[test]
    fn a_cancelled_gesture_ends_and_leaves_no_tap() {
        let mut gestures = GestureRecognizer::default();
        feed(&mut gestures, &[&[at(1, 0.0, 0.0)], &[at(1, 10.0, 0.0)]]);
        let mut events = Vec::new();
        gestures.cancel(&mut events);
        assert_eq!(events, [GestureEvent::End]);
        assert_eq!(feed(&mut gestures, &[&[]]), [[]]);

        // A press that was not a gesture yet ends without a word.
        let mut gestures = GestureRecognizer::default();
        feed(&mut gestures, &[&[at(1, 0.0, 0.0)]]);
        let mut events = Vec::new();
        gestures.cancel(&mut events);
        assert_eq!(feed(&mut gestures, &[&[]]), [[]]);
        assert_eq!(events, []);
    }
}
