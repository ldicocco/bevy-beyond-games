// Earliest due date: the part that is due first; among equals, the one
// that arrived first.
fn dispatch(now, parts) {
    let best = parts[0];
    for part in parts {
        if part.due_s < best.due_s {
            best = part;
        }
    }
    best.serial
}
