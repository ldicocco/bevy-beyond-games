//! Recordings read from CSV, and the alarm list written to it, in the
//! language in use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ch02_workbench::cell::{Alarm, AlarmKind};
use ch02_workbench::files::{alarm_message, read_recording, write_alarms};
use ch02_workbench::i18n::Localization;
use fluent_bundle::FluentResource;

/// A file in this test binary's own temporary directory.
fn temporary(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn localization(language: &str) -> Localization {
    let text = include_str!("../assets/i18n/de/workbench.ftl").to_owned();
    let german = FluentResource::try_new(text).expect("the German texts parse");
    Localization::new(
        language,
        &HashMap::from([("de".to_owned(), Arc::new(german))]),
    )
}

fn alarms() -> Vec<Alarm> {
    vec![
        Alarm {
            at_s: 86_400.0 + 6.0 * 3600.0 + 2.0,
            source: "VT-130".into(),
            unit: "mm/s",
            kind: AlarmKind::High {
                value: 4.62,
                limit: 4.5,
            },
            active: false,
        },
        Alarm {
            at_s: 86_400.0 + 6.0 * 3600.0 + 3.0,
            source: "ST30".into(),
            unit: "",
            kind: AlarmKind::Down,
            active: true,
        },
    ]
}

#[test]
fn the_sample_recording_has_a_series_per_column_after_the_time() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/recordings/line_sensors.csv");
    let recording = read_recording(&path).unwrap();
    assert_eq!(recording.name, "line_sensors.csv");
    assert_eq!(recording.rows, 241);
    let names: Vec<&str> = recording.series.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "oven_temp_c",
            "conveyor_speed_m_min",
            "vibration_mm_s",
            "power_kw"
        ]
    );
    for (_, trend) in &recording.series {
        assert_eq!(trend.len(), 241);
    }
    let (_, oven) = &recording.series[0];
    assert_eq!(oven.span().unwrap().0, 0.0);
}

#[test]
fn a_recording_says_which_row_is_broken() {
    let path = temporary("ch02-broken.csv");
    std::fs::write(&path, "time_s,a\n0,1.5\n1, 2\n2,n/a\n").unwrap();
    let error = read_recording(&path).err().unwrap();
    assert_eq!(error, "row 4: \"n/a\" is not a number");

    std::fs::write(&path, "time_s\n0\n").unwrap();
    let error = read_recording(&path).err().unwrap();
    assert_eq!(error, "expected a time column and at least one signal");
}

#[test]
fn alarm_messages_use_the_languages_numbers() {
    let [high, down] = alarms().try_into().unwrap();
    let en = localization("en");
    let de = localization("de");
    assert_eq!(
        alarm_message(&high, &en),
        "4.6 mm/s, above the limit of 4.5 mm/s"
    );
    assert_eq!(
        alarm_message(&high, &de),
        "4,6 mm/s, über der Grenze von 4,5 mm/s"
    );
    assert_eq!(alarm_message(&down, &de), "Station gestoppt");
}

#[test]
fn exported_alarms_read_back_as_csv() {
    let path = temporary("ch02-alarms-de.csv");
    let count = write_alarms(&path, &alarms(), &localization("de")).unwrap();
    assert_eq!(count, 2);
    let mut reader = csv::Reader::from_path(&path).unwrap();
    assert_eq!(
        reader.headers().unwrap(),
        vec!["time_s", "source", "message", "active"]
    );
    let rows: Vec<Vec<String>> = reader
        .records()
        .map(|r| r.unwrap().iter().map(str::to_owned).collect())
        .collect();
    assert_eq!(
        rows,
        [
            [
                "108002",
                "VT-130",
                "4,6 mm/s, über der Grenze von 4,5 mm/s",
                "false"
            ],
            ["108003", "ST30", "Station gestoppt", "true"],
        ]
    );
}
