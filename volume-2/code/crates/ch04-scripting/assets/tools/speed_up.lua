-- A tool script: through reflection it finds every entity with
-- `StationParams` and shortens its cycle time by ten percent.
function speed_up()
    local world = import_namespace("bms").world
    -- The full type path: Chapter 2's crate, linked into the same program,
    -- registers a `StationParams` of its own, so the short name is ambiguous.
    local Params = world.get_type_by_name("ch04_world_access::StationParams")
    local changed = 0
    -- Each result is a list: the entity, then the components asked for.
    for _, result in ipairs(world.query():component(Params):build()) do
        local params = result[2]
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
    local reached, bms = pcall(import_namespace, "bms")
    return {
        names = names,
        world = reached and bms.world ~= nil,
        io = io ~= nil,
        os = os ~= nil,
        random = math.random ~= nil,
    }
end
