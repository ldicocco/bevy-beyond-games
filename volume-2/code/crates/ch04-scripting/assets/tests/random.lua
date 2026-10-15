-- Draws a random number of its own: not allowed in a rule.
function dispatch(now, parts)
    return parts[math.random(#parts)].serial
end
