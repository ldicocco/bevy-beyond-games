-- Reaches for the clock, which rules do not have.
function dispatch(now, parts)
    return parts[1].serial + os.time()
end
