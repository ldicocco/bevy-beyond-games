// harness: headless
//! A trial of `uom` on the cell's quantities: what typed units catch, and
//! why they cannot be the units of the signal layer.
//!
//! Run with: `cargo run -p ch06-signals --example ch06_units`

use uom::fmt::DisplayStyle::Abbreviation;
use uom::si::f64::{
    Length, TemperatureInterval, ThermodynamicTemperature, Time, Velocity,
};
use uom::si::length::millimeter;
use uom::si::temperature_interval::kelvin;
use uom::si::thermodynamic_temperature::{degree_celsius, degree_fahrenheit};
use uom::si::time::second;
use uom::si::velocity::{meter_per_second, millimeter_per_second};

fn main() {
    // ANCHOR: typed
    // The drive reports millimeters per second; the model thinks in meters.
    let speed = Velocity::new::<millimeter_per_second>(498.0);
    let travel: Length = speed * Time::new::<second>(6.0);
    println!(
        "{:.3} for 6 s: {:.0}",
        speed.into_format_args(meter_per_second, Abbreviation),
        travel.into_format_args(millimeter, Abbreviation)
    );
    // `speed + travel` does not compile: a speed is not a length.

    // A temperature is a point on a scale; a change of temperature is not.
    let oven = ThermodynamicTemperature::new::<degree_celsius>(182.3);
    let rise = TemperatureInterval::new::<kelvin>(10.0);
    let hotter = oven + rise;
    println!(
        "{:.1} + {:.1} = {:.1} = {:.1}",
        oven.into_format_args(degree_celsius, Abbreviation),
        rise.into_format_args(kelvin, Abbreviation),
        hotter.into_format_args(degree_celsius, Abbreviation),
        hotter.into_format_args(degree_fahrenheit, Abbreviation)
    );
    // `oven + oven` does not compile, and neither does `hotter - oven`: the
    // interval between two temperatures goes through plain numbers.
    let margin = TemperatureInterval::new::<kelvin>(
        hotter.get::<degree_celsius>() - oven.get::<degree_celsius>(),
    );
    println!(
        "margin: {:.1}",
        margin.into_format_args(kelvin, Abbreviation)
    );
    // ANCHOR_END: typed

    // ANCHOR: parse
    // A unit written in a file: the quantity's type must be known already,
    // and only uom's own spellings are understood.
    for text in ["182.3 °C", "182.3 degrees Celsius", "182.3 degC"] {
        match text.parse::<ThermodynamicTemperature>() {
            Ok(t) => println!("{text:>22} -> {:.2} K", t.value),
            Err(e) => println!("{text:>22} -> {e:?}"),
        }
    }
    // ANCHOR_END: parse
}
