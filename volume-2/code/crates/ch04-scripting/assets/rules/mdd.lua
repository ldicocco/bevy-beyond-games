-- Modified due date: a part that can no longer make its due date counts as
-- due when it could be finished at the earliest. Late parts then compete by
-- their measuring time, as in SPT; parts on time, by their due dates.
function dispatch(now, parts)
    local best, best_due = nil, math.huge
    for _, part in ipairs(parts) do
        local due = math.max(part.due_s, now + part.work_s)
        if due < best_due then
            best, best_due = part, due
        end
    end
    return best.serial
end
