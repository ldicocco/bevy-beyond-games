# The workbench's texts, in English. English is compiled into the
# application (see src/i18n.rs): every message must exist here, and every
# other language falls back to this file for the messages it lacks.

## Views

view-scene = Scene
view-stations = Stations
view-trends = Trends
view-alarms = Alarms
view-log = Log

## Menus and dialogs

menu-file = File
menu-open-recording = Open recording…
menu-recent = Open recent
menu-export-alarms = Export alarms…
menu-quit = Quit
menu-view = View
menu-reset-layout = Reset layout
menu-language = Language
dialog-open-recording = Open a sensor recording
dialog-export-alarms = Export the alarm list
filter-csv = CSV files

## The station table

col-station = Station
col-state = State
col-temperature = Temperature
col-vibration = Vibration
col-value = Value
col-limit = Limit
state-running = Running
state-starved = Starved
state-blocked = Blocked
state-down = Down

## The status bar

status-blocked =
    { $count ->
        [0] No station waiting
        [one] One station waiting
       *[other] { $count } stations waiting
    }
status-alarms =
    { $count ->
        [one] one active alarm
       *[other] { $count } active alarms
    }

## Trends

trends-source = Source
trends-live = Live
trends-samples = { $samples } samples, { $drawn } drawn
trends-none = Select a station in the station table.

## Alarms

col-time = Time
col-source = Source
col-message = Message
alarm-high = { $value } { $unit }, above the limit of { $limit } { $unit }
alarm-down = Station stopped
alarm-active = active
alarm-cleared = cleared

## The log

log-layout-default = Started with the default layout.
log-layout-restored = Layout restored from { $path }.
log-layout-dropped = The saved layout names a view this version does not have: { $view }.
log-layout-added = New view added to the layout: { $view }.
log-layout-refused = The saved layout was not used: { $reason }
log-layout-reset = Layout reset.
log-language = Language: { $language }.
log-recording =
    Loaded { $file }: { $rows ->
        [one] one row
       *[other] { $rows } rows
    }, { $series } series.
log-recording-failed = Could not load { $file }: { $reason }
log-export =
    Exported { $count ->
        [one] one alarm
       *[other] { $count } alarms
    } to { $file }.
log-export-failed = Could not export the alarms: { $reason }

## The docking crate's own texts (egui_dock's Translations)

dock-close = Close
dock-eject = Eject
dock-hide-tab-bar = Hide tab bar
dock-show-tab-bar = Show tab bar
dock-close-disabled = This group contains views that cannot be closed.
dock-close-window = Close window
dock-close-window-menu-hint = Right-click to close this window.
dock-close-window-modifier-hint = Hold Shift to close this window.
dock-close-window-modifier-menu-hint = Hold Shift or right-click to close this window.
dock-close-window-disabled = This window contains views that cannot be closed.
dock-minimize = Minimize window
dock-minimize-menu-hint = Right-click to minimize this window.
dock-minimize-modifier-hint = Hold Shift to minimize this window.
dock-minimize-modifier-menu-hint = Hold Shift or right-click to minimize this window.
