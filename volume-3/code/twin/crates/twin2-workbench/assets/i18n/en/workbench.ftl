# The twin workbench's texts, in English. Both languages are compiled into
# the workbench (see src/i18n.rs); every message must exist here, and German
# falls back to this file for the messages it lacks.

## Views

view-scene = Scene
view-stations = Stations
view-trends = Trends
view-alarms = Alarms
view-inspector = Inspector
view-signals = Signals
view-desk = Commands
view-developer = Developer
view-recording = Recording
view-schematic = Schematic

## Stations

status-working = working
status-starved = starved
status-blocked = blocked
status-down = down
status-maintenance = maintenance

col-station = Station
col-status = Status
col-utilization = Utilization
col-oee = OEE
col-good = Good
col-scrap = Scrap
col-failures = Failures
col-time = Time
col-message = Message
col-tag = Signal
col-value = Value
col-quality = Quality

## Trends

trend-throughput = Throughput (parts/h)
trend-wip = Work in progress
trend-belt = Belt to

## Alarms

alarms-none = No station has an alarm.
alarms-log = The line's alarm log
alarm-active = active
alarm-cleared = cleared, not acknowledged
alarm-acknowledged = acknowledged
alarm-acknowledge = Acknowledge

## Inspector

inspector-none = Select a station in the scene or the table.
inspector-gone = This station no longer exists.
inspector-cycle = Mean cycle time

## Recording

recording-none = No recording is open: File, Open recording...
recording-play = Play
recording-pause = Pause
recording-previous = < Breakdown
recording-next = Breakdown >
recording-jump = jump
recording-step = step
recording-samples = samples

## Commands

desk-pending = waiting
desk-applied = applied
desk-rejected = rejected

## Files

dialog-open-scenario = Open scenario
dialog-save-scenario = Save scenario as
dialog-export-alarms = Export alarms
filter-scenario = Scenarios
filter-csv = CSV files
dialog-open-recording = Open recording
filter-recording = Recordings

## Menus

menu-file = File
menu-save = Save scenario
menu-save-as = Save scenario as...
menu-open = Open scenario...
menu-load-newest = Load newest scenario
menu-open-recording = Open recording...
menu-export-alarms = Export alarms...
menu-quit = Quit
menu-run = Run
menu-pause = Pause
menu-faster = Faster
menu-slower = Slower
menu-acknowledge = Acknowledge alarm
menu-take-control = Take control
menu-release-control = Release control
menu-restart = Restart the run
menu-view = View
menu-reset-layout = Reset layout
menu-line-view = The whole line
menu-top-view = Top view
menu-side-view = Side view
menu-frame = Frame selection
menu-language = Language
menu-help = Help
menu-shortcuts = Keyboard shortcuts

look-engineering = Engineering look
look-presentation = Presentation look
quality-low = Quality: low
quality-medium = Quality: medium
quality-high = Quality: high

## Run controls and status bar

run-running = Running
run-paused = Paused
run-resume = Resume
run-control = Control
run-control-free = Nobody has control
status-throughput = Throughput

## The docking crate's own texts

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
