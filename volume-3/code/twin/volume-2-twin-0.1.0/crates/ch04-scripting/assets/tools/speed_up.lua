-- A tool script: through reflection it finds every entity with
-- `StationParams` and shortens its cycle time by ten percent.
function speed_up()
    -- The full type path: Chapter 2's crate, linked into the same program,
    -- registers a `StationParams` of its own, so the short name is ambiguous.
    local Params = world.get_type_by_name("ch04_world_access::StationParams")
    local changed = 0
    for _, result in ipairs(world.query():component(Params):build()) do
        local params = result:components()[1]
        params.mean_cycle_s = params.mean_cycle_s * 0.9
        changed = changed + 1
    end
    return changed
end

-- What the script can see.
function inventory()
    local names = 0
    for _ in pairs(_G) do
        names = names + 1
    end
    return {
        names = names,
        world = world ~= nil,
        io = io ~= nil,
        os = os ~= nil,
        random = math.random ~= nil,
    }
end
