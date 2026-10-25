-- Shortest processing time: the part with the shortest planned measuring
-- time; among equals, the one that arrived first.
function dispatch(now, parts)
    local best = parts[1]
    for _, part in ipairs(parts) do
        if part.work_s < best.work_s then
            best = part
        end
    end
    return best.serial
end
