-- Earliest due date: the part that is due first; among equals, the one
-- that arrived first.
function dispatch(now, parts)
    local best = parts[1]
    for _, part in ipairs(parts) do
        if part.due_s < best.due_s then
            best = part
        end
    end
    return best.serial
end
