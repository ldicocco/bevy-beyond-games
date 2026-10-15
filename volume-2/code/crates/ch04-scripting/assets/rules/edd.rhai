// Earliest due date, in Rhai: arrays count from 0, fields are read the same
// way as in Lua.
fn dispatch(now, parts) {
    let best = parts[0];
    for part in parts {
        if part.due_s < best.due_s {
            best = part;
        }
    }
    best.serial
}
