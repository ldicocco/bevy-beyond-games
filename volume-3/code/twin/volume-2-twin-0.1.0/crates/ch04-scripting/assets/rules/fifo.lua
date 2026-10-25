-- First in, first out: the part that has waited longest.
-- `parts` lists the waiting parts in the order they arrived.
function dispatch(now, parts)
    return parts[1].serial
end
