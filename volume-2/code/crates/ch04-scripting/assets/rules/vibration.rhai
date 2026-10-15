// Condition-based maintenance: service when the vibration sensor reads
// more than 4 mm/s, twice the level of a new machine.
fn service(machine) {
    machine.vibration_mm_s > 4.0
}
