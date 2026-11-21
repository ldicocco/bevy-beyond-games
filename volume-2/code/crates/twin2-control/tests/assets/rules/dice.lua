-- Rolls dice of its own, which rules do not have.
function dispatch(now, parts)
    return parts[math.random(#parts)].serial
end
