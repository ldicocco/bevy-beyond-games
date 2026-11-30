//! A user at the keyboard, scripted: the demo opens the console and types
//! a few commands, one key event per frame, and copies what the console
//! shows to standard output.

use std::collections::VecDeque;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_console::{ConsoleCommandEntered, PrintConsoleLine};

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Typing>()
            .add_systems(First, type_script)
            .add_systems(Last, echo_console);
    }
}

/// Seconds of real time, and what the user types then. A backquote opens
/// the console; a newline is the Enter key.
const SCRIPT: &[(f32, &str)] = &[
    (0.8, "`"),
    (1.4, "speed 4\n"),
    (2.6, "fail oven --for 30\n"),
    (4.0, "fail presss\n"),
    (5.2, "seed 42\n"),
    (8.6, "kpi\n"),
    (10.6, "help\n"),
];

/// Key events still to send, one per frame.
#[derive(Resource, Default)]
struct Typing {
    next: usize,
    queue: VecDeque<(KeyCode, Key, ButtonState)>,
}

fn type_script(
    time: Res<Time<Real>>,
    mut typing: ResMut<Typing>,
    window: Single<Entity, With<PrimaryWindow>>,
    mut keys: MessageWriter<KeyboardInput>,
) {
    while let Some((at, text)) = SCRIPT.get(typing.next) {
        if time.elapsed_secs() < *at {
            break;
        }
        typing.next += 1;
        for c in text.chars() {
            let (code, key) = key_for(c);
            typing
                .queue
                .push_back((code, key.clone(), ButtonState::Pressed));
            typing.queue.push_back((code, key, ButtonState::Released));
        }
    }
    let Some((key_code, logical_key, state)) = typing.queue.pop_front() else {
        return;
    };
    // egui takes text only from messages addressed to its window.
    let text = match (&logical_key, state) {
        (Key::Character(c), ButtonState::Pressed) => Some(c.clone()),
        (Key::Space, ButtonState::Pressed) => Some(" ".into()),
        _ => None,
    };
    keys.write(KeyboardInput {
        key_code,
        logical_key,
        state,
        text,
        repeat: false,
        window: *window,
    });
}

/// The key a US keyboard types a character with.
fn key_for(c: char) -> (KeyCode, Key) {
    let character = |code| (code, Key::Character(c.to_string().into()));
    match c {
        '\n' => (KeyCode::Enter, Key::Enter),
        ' ' => (KeyCode::Space, Key::Space),
        '`' => character(KeyCode::Backquote),
        '-' => character(KeyCode::Minus),
        '.' => character(KeyCode::Period),
        'a'..='z' => {
            let code = [
                KeyCode::KeyA,
                KeyCode::KeyB,
                KeyCode::KeyC,
                KeyCode::KeyD,
                KeyCode::KeyE,
                KeyCode::KeyF,
                KeyCode::KeyG,
                KeyCode::KeyH,
                KeyCode::KeyI,
                KeyCode::KeyJ,
                KeyCode::KeyK,
                KeyCode::KeyL,
                KeyCode::KeyM,
                KeyCode::KeyN,
                KeyCode::KeyO,
                KeyCode::KeyP,
                KeyCode::KeyQ,
                KeyCode::KeyR,
                KeyCode::KeyS,
                KeyCode::KeyT,
                KeyCode::KeyU,
                KeyCode::KeyV,
                KeyCode::KeyW,
                KeyCode::KeyX,
                KeyCode::KeyY,
                KeyCode::KeyZ,
            ][(c as u8 - b'a') as usize];
            character(code)
        }
        '0'..='9' => {
            let code = [
                KeyCode::Digit0,
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
            ][(c as u8 - b'0') as usize];
            character(code)
        }
        _ => panic!("the demo cannot type {c:?}"),
    }
}

/// What the console shows: the command lines entered, and every line
/// printed to it (replies, clap's messages, captured log lines).
fn echo_console(
    mut entered: MessageReader<ConsoleCommandEntered>,
    mut lines: MessageReader<PrintConsoleLine>,
) {
    for command in entered.read() {
        let line =
            [std::slice::from_ref(&command.command_name), &command.args].concat();
        println!("console| $ {}", line.join(" "));
    }
    for line in lines.read() {
        for part in strip_ansi(&line.line).lines() {
            println!("console| {part}");
        }
    }
}

/// Log lines carry ANSI color codes, for the console to color them.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // An escape sequence ends with a letter.
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}
