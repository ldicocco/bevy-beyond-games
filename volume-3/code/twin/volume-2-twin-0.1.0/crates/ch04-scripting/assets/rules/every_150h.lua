-- Preventive maintenance after every 150 operating hours, in Lua.
function service(machine)
    return machine.hours_since_service >= 150.0
end
