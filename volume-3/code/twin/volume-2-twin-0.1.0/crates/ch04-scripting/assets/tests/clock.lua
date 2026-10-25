-- Uses the clock: not allowed in a rule.
function dispatch(now, parts)
    if os.time() % 2 == 0 then
        return parts[1].serial
    end
    return parts[#parts].serial
end
