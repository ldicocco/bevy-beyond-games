// The mill's tools wear: a planned stop after an operating hour since the
// mill was last as good as new, before a breakdown becomes likely.
fn service(station) {
    station.hours_since_service >= 1.0
}
