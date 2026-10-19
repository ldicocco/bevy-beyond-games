//! # ch14-node-logic: what the chapter's node decides on its own
//!
//! The control logic of the ESP32 node of Volume 2, Chapter 14: a light
//! barrier that counts parts, a temperature and humidity sensor, and a relay
//! that switches a heater. The logic knows no hardware. It reads inputs and
//! drives outputs through [`NodeIo`], and talks to the application through
//! [`twin2_messages`], so the same code runs:
//!
//! - in the firmware, with the board's pins and sensor (`ch14-node`);
//! - on a computer, against a simulated bench (`ch14-esp32`'s `sim`);
//! - in tests, against a scripted one. (Chapter 19 gives a node built the
//!   same way inputs from the twin: hardware in the loop.)
//!
//! The node keeps itself safe. It drops the relay when the application
//! stops sending, when the temperature passes a limit compiled into it, and
//! when its sensor fails, and it refuses commands that would break those
//! rules, whatever the application asked for.

#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

#[cfg(feature = "mqtt")]
pub mod mqtt;

use twin2_messages::{
    Hello, HostMessage, NodeMessage, NodeName, PROTOCOL, Point, PointInfo, PointName,
    Quality, Reading, Refusal, Value,
};

// ANCHOR: points
/// The node's points, in the order its `Hello` declares them.
pub const BARRIER: Point = Point(0);
pub const PARTS: Point = Point(1);
pub const TEMPERATURE: Point = Point(2);
pub const HUMIDITY: Point = Point(3);
pub const RELAY: Point = Point(4);
pub const INTERLOCK: Point = Point(5);

/// Name and writability of each point.
pub const POINTS: [(&str, bool); 6] = [
    ("barrier", false),   // bool: the beam is interrupted
    ("parts", false),     // int: parts counted since boot
    ("temp", false),      // int: thousandths of a degree Celsius
    ("humidity", false),  // int: thousandths of a percent
    ("relay", true),      // bool: the heater's relay (the only output)
    ("interlock", false), // int: why the relay is held off (Interlock)
];
// ANCHOR_END: points

// ANCHOR: node_io
/// Everything the node's logic needs from the hardware. The firmware
/// implements it with the board's pins and sensor, the host simulation
/// with a simulated bench, the tests with a scripted one.
pub trait NodeIo {
    /// The node's clock: microseconds since boot.
    fn now_us(&self) -> u64;
    /// The light barrier's input, as wired: `true` while the beam is
    /// interrupted. Raw: it may bounce.
    fn barrier(&mut self) -> bool;
    /// A measurement that completed since the last call, if any. A sensor
    /// takes milliseconds to measure, so that happens elsewhere, and the
    /// logic only collects the result.
    fn climate(&mut self) -> Option<Result<Climate, SensorFault>>;
    /// Switches the relay.
    fn set_relay(&mut self, on: bool);
}

/// One measurement of the temperature and humidity sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Climate {
    pub milli_celsius: i32,
    pub milli_percent: i32,
}

/// The sensor did not answer, or its answer failed its checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorFault;
// ANCHOR_END: node_io

// ANCHOR: limits
/// Rules compiled into the node. The application cannot change them; it
/// can only find out about them, when a command is refused.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// A barrier change counts only once it has held this long.
    pub debounce_us: u64,
    /// No message from the application for this long: the relay drops.
    pub heartbeat_timeout_us: u64,
    /// Above this temperature the relay drops, and stays off until the
    /// temperature is `hysteresis_milli_celsius` lower.
    pub max_milli_celsius: i32,
    pub hysteresis_milli_celsius: i32,
    /// No good measurement for this long: the relay drops.
    pub sensor_timeout_us: u64,
    /// The relay switches on at most once in this interval.
    pub relay_min_interval_us: u64,
    /// Every point is reported at least this often.
    pub refresh_us: u64,
}

pub const LIMITS: Limits = Limits {
    debounce_us: 10_000,
    heartbeat_timeout_us: 1_000_000,
    max_milli_celsius: 60_000,
    hysteresis_milli_celsius: 5_000,
    sensor_timeout_us: 3_000_000,
    relay_min_interval_us: 500_000,
    refresh_us: 1_000_000,
};
// ANCHOR_END: limits

// ANCHOR: interlock
/// Why the relay is held off, reported as the `interlock` point's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Interlock {
    None = 0,
    /// No heartbeat (or any other message) from the application.
    Heartbeat = 1,
    /// The temperature passed the node's limit.
    OverTemperature = 2,
    /// No good measurement from the sensor.
    SensorFault = 3,
}
// ANCHOR_END: interlock

impl Interlock {
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Interlock::None,
            1 => Interlock::Heartbeat,
            2 => Interlock::OverTemperature,
            3 => Interlock::SensorFault,
            _ => return None,
        })
    }

    pub fn describe(self) -> &'static str {
        match self {
            Interlock::None => "none",
            Interlock::Heartbeat => "no heartbeat",
            Interlock::OverTemperature => "over temperature",
            Interlock::SensorFault => "sensor fault",
        }
    }
}

// ANCHOR: debouncer
/// Accepts a new level of a bouncing input only once it has held for a
/// while, and remembers when it started: when the bouncing stopped, a few
/// milliseconds after the input really changed.
#[derive(Clone, Copy, Debug)]
pub struct Debouncer {
    stable: bool,
    candidate: bool,
    since_us: u64,
}

impl Debouncer {
    pub const fn new(level: bool) -> Self {
        Self {
            stable: level,
            candidate: level,
            since_us: 0,
        }
    }

    /// Feeds one raw sample. Returns the time the new level started when the
    /// debounced level changes.
    pub fn update(&mut self, raw: bool, now_us: u64, hold_us: u64) -> Option<u64> {
        if raw != self.candidate {
            self.candidate = raw;
            self.since_us = now_us;
        }
        if self.candidate != self.stable && now_us - self.since_us >= hold_us {
            self.stable = self.candidate;
            return Some(self.since_us);
        }
        None
    }

    pub fn level(&self) -> bool {
        self.stable
    }
}
// ANCHOR_END: debouncer

/// The node's state and logic. One instance runs on the node; the
/// application never sees it, only its messages.
pub struct Node {
    name: NodeName,
    limits: Limits,
    barrier: Debouncer,
    parts: i32,
    /// The latest measurement, and whether it is good.
    climate: Option<Climate>,
    climate_quality: Quality,
    last_good_climate_us: Option<u64>,
    /// What the application asked for, as far as the rules allow.
    relay_wanted: bool,
    relay_on: bool,
    relay_switched_on_us: Option<u64>,
    interlock: Interlock,
    /// The last message from the application: its heartbeat.
    last_heard_us: Option<u64>,
    next_refresh_us: u64,
    /// The latest time stamped on a reading so far.
    last_at_us: u64,
    said_hello: bool,
}

impl Node {
    /// A node named `name` (at most 16 bytes; longer names are cut).
    pub fn new(name: &str, limits: Limits) -> Self {
        let mut node_name = NodeName::new();
        for c in name.chars() {
            if node_name.push(c).is_err() {
                break;
            }
        }
        Self {
            name: node_name,
            limits,
            barrier: Debouncer::new(false),
            parts: 0,
            climate: None,
            climate_quality: Quality::Bad,
            last_good_climate_us: None,
            relay_wanted: false,
            relay_on: false,
            relay_switched_on_us: None,
            interlock: Interlock::Heartbeat,
            last_heard_us: None,
            next_refresh_us: 0,
            last_at_us: 0,
            said_hello: false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn relay_on(&self) -> bool {
        self.relay_on
    }

    pub fn interlock(&self) -> Interlock {
        self.interlock
    }

    pub fn parts(&self) -> i32 {
        self.parts
    }

    /// The node's introduction: protocol, name, uptime and points.
    pub fn hello(&self, now_us: u64) -> NodeMessage {
        let mut points = twin2_messages::heapless::Vec::new();
        for (name, writable) in POINTS {
            let name = PointName::try_from(name).expect("point names are short");
            let _ = points.push(PointInfo { name, writable });
        }
        NodeMessage::Hello(Hello {
            protocol: PROTOCOL,
            node: self.name.clone(),
            uptime_us: now_us,
            points,
        })
    }

    // ANCHOR: scan
    /// One scan, like a PLC's: read the inputs, apply the rules, drive the
    /// outputs, and report what changed.
    pub fn scan(&mut self, io: &mut impl NodeIo, out: &mut impl FnMut(NodeMessage)) {
        let now = io.now_us();
        if !self.said_hello {
            self.said_hello = true;
            out(self.hello(now)); // so that a host can tell the node restarted
        }
        // The light barrier: debounced, a part counted on each interruption.
        let raw = io.barrier();
        if let Some(edge_us) = self.barrier.update(raw, now, self.limits.debounce_us) {
            // Dated to when the new level began, not when it was confirmed.
            self.report(BARRIER, edge_us, out);
            if self.barrier.level() {
                self.parts += 1;
                self.report(PARTS, edge_us, out);
            }
        }
        // The sensor: a new measurement, or a failed one.
        if let Some(result) = io.climate() {
            match result {
                Ok(climate) => {
                    self.climate = Some(climate);
                    self.climate_quality = Quality::Good;
                    self.last_good_climate_us = Some(now);
                }
                Err(SensorFault) => self.climate_quality = Quality::Bad,
            }
            self.report(TEMPERATURE, now, out);
            self.report(HUMIDITY, now, out);
        }
        // The rules, then the output.
        let interlock = self.check_interlocks(now);
        if interlock != self.interlock {
            self.interlock = interlock;
            self.report(INTERLOCK, now, out);
        }
        if interlock != Interlock::None {
            // The defined state holds until the application asks again.
            self.relay_wanted = false;
        }
        if self.relay_on && !self.relay_wanted {
            self.switch_relay(false, now, io, out);
        }
        // Every point at least once per refresh period.
        if now >= self.next_refresh_us {
            self.next_refresh_us = now + self.limits.refresh_us;
            self.report_all(now, out);
        }
    }
    // ANCHOR_END: scan

    // ANCHOR: interlocks
    /// Which rule, if any, holds the relay off now. The order is the order
    /// of importance: a dead application explains everything else.
    fn check_interlocks(&self, now: u64) -> Interlock {
        let heard = self.last_heard_us;
        if heard.is_none_or(|t| now - t > self.limits.heartbeat_timeout_us) {
            return Interlock::Heartbeat;
        }
        if let Some(climate) = self.climate {
            let limit = self.limits.max_milli_celsius;
            let release = limit - self.limits.hysteresis_milli_celsius;
            let hot = climate.milli_celsius > limit
                || (self.interlock == Interlock::OverTemperature
                    && climate.milli_celsius > release);
            if hot {
                return Interlock::OverTemperature;
            }
        }
        let good = self.last_good_climate_us;
        if self.climate_quality != Quality::Good
            || good.is_none_or(|t| now - t > self.limits.sensor_timeout_us)
        {
            return Interlock::SensorFault;
        }
        Interlock::None
    }
    // ANCHOR_END: interlocks

    // ANCHOR: receive
    /// A message from the application. Any message is a sign of life.
    pub fn receive(
        &mut self,
        message: HostMessage,
        io: &mut impl NodeIo,
        out: &mut impl FnMut(NodeMessage),
    ) {
        let now = io.now_us();
        self.last_heard_us = Some(now);
        match message {
            HostMessage::Describe => {
                out(self.hello(now));
                self.report_all(now, out);
            }
            HostMessage::Heartbeat { .. } => {}
            HostMessage::Write { seq, point, value } => {
                let refused = self.write(point, value, now, io, out).err();
                out(NodeMessage::Ack { seq, refused });
            }
        }
    }

    /// A write, checked against the node's rules before it touches a pin.
    fn write(
        &mut self,
        point: Point,
        value: Value,
        now: u64,
        io: &mut impl NodeIo,
        out: &mut impl FnMut(NodeMessage),
    ) -> Result<(), Refusal> {
        if usize::from(point.0) >= POINTS.len() {
            return Err(Refusal::UnknownPoint);
        }
        if point != RELAY {
            return Err(Refusal::NotWritable);
        }
        let Value::Bool(on) = value else {
            return Err(Refusal::WrongType);
        };
        if on && !self.relay_on {
            // Switching off is always allowed; switching on must pass the
            // rules. This message is itself a heartbeat, so check them now.
            if self.check_interlocks(now) != Interlock::None {
                return Err(Refusal::Interlocked);
            }
            let last = self.relay_switched_on_us;
            if last.is_some_and(|t| now - t < self.limits.relay_min_interval_us) {
                return Err(Refusal::TooSoon);
            }
        }
        self.relay_wanted = on;
        if on != self.relay_on {
            self.switch_relay(on, now, io, out);
        }
        Ok(())
    }
    // ANCHOR_END: receive

    fn switch_relay(
        &mut self,
        on: bool,
        now: u64,
        io: &mut impl NodeIo,
        out: &mut impl FnMut(NodeMessage),
    ) {
        io.set_relay(on);
        self.relay_on = on;
        if on {
            self.relay_switched_on_us = Some(now);
        }
        self.report(RELAY, now, out);
    }

    /// Every point's current value: "still true at `now`".
    fn report_all(&mut self, now: u64, out: &mut impl FnMut(NodeMessage)) {
        for index in 0..POINTS.len() {
            self.report(Point(index as u8), now, out);
        }
    }

    // ANCHOR: report
    /// Sends the current value of `point`, true since `at_us`. The node never
    /// stamps a time earlier than one it already sent: an edge is dated back
    /// to when the level began, and without this rule it could land before
    /// a reading sent meanwhile, which a host would take for a restart.
    fn report(&mut self, point: Point, at_us: u64, out: &mut impl FnMut(NodeMessage)) {
        let at_us = at_us.max(self.last_at_us);
        self.last_at_us = at_us;
        let climate = self.climate.unwrap_or(Climate {
            milli_celsius: 0,
            milli_percent: 0,
        });
        let (value, quality) = match point {
            BARRIER => (Value::Bool(self.barrier.level()), Quality::Good),
            PARTS => (Value::Int(self.parts), Quality::Good),
            TEMPERATURE => (Value::Int(climate.milli_celsius), self.climate_quality),
            HUMIDITY => (Value::Int(climate.milli_percent), self.climate_quality),
            RELAY => (Value::Bool(self.relay_on), Quality::Good),
            _ => (Value::Int(self.interlock as i32), Quality::Good),
        };
        out(NodeMessage::Reading(Reading {
            point,
            value,
            at_us,
            quality,
        }));
    }
    // ANCHOR_END: report
}

#[cfg(test)]
mod tests;
