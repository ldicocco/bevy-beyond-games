# Die Texte der Werkbank, auf Deutsch. Fehlt hier eine Nachricht, zeigt die
# Werkbank den englischen Text.

## Ansichten

view-scene = Szene
view-stations = Stationen
view-trends = Verläufe
view-alarms = Alarme
view-log = Protokoll

## Menüs und Dialoge

menu-file = Datei
menu-open-recording = Aufzeichnung öffnen…
menu-recent = Zuletzt geöffnet
menu-export-alarms = Alarme exportieren…
menu-quit = Beenden
menu-view = Ansicht
menu-reset-layout = Anordnung zurücksetzen
menu-language = Sprache
dialog-open-recording = Eine Sensoraufzeichnung öffnen
dialog-export-alarms = Die Alarmliste exportieren
filter-csv = CSV-Dateien

## Die Stationstabelle

col-station = Station
col-state = Zustand
col-temperature = Temperatur
col-vibration = Schwingung
col-value = Wert
col-limit = Grenze
state-running = In Betrieb
state-starved = Wartet auf Teile
state-blocked = Ausgang belegt
state-down = Gestoppt

## Die Statusleiste

status-blocked =
    { $count ->
        [0] Keine Station wartet
        [one] Eine Station wartet
       *[other] { $count } Stationen warten
    }
status-alarms =
    { $count ->
        [one] ein aktiver Alarm
       *[other] { $count } aktive Alarme
    }

## Verläufe

trends-source = Quelle
trends-live = Live
trends-samples = { $samples } Messwerte, { $drawn } gezeichnet
trends-none = Wählen Sie in der Stationstabelle eine Station aus.

## Alarme

col-time = Zeit
col-source = Quelle
col-message = Meldung
alarm-high = { $value } { $unit }, über der Grenze von { $limit } { $unit }
alarm-down = Station gestoppt
alarm-active = aktiv
alarm-cleared = gegangen

## Das Protokoll

log-layout-default = Mit der Standardanordnung gestartet.
log-layout-restored = Anordnung aus { $path } wiederhergestellt.
log-layout-dropped = Die gespeicherte Anordnung nennt eine Ansicht, die es in dieser Version nicht gibt: { $view }.
log-layout-added = Neue Ansicht in die Anordnung aufgenommen: { $view }.
log-layout-refused = Die gespeicherte Anordnung wurde nicht verwendet: { $reason }
log-layout-reset = Anordnung zurückgesetzt.
log-language = Sprache: { $language }.
log-recording =
    { $file } geladen: { $rows ->
        [one] eine Zeile
       *[other] { $rows } Zeilen
    }, { $series } Reihen.
log-recording-failed = { $file } konnte nicht geladen werden: { $reason }
log-export =
    { $count ->
        [one] Ein Alarm
       *[other] { $count } Alarme
    } nach { $file } exportiert.
log-export-failed = Die Alarme konnten nicht exportiert werden: { $reason }

## Die Texte der Docking-Bibliothek (egui_dock)

dock-close = Schließen
dock-eject = Abtrennen
dock-hide-tab-bar = Reiterleiste ausblenden
dock-show-tab-bar = Reiterleiste einblenden
dock-close-disabled = Diese Gruppe enthält Ansichten, die nicht geschlossen werden können.
dock-close-window = Fenster schließen
dock-close-window-menu-hint = Rechtsklick schließt dieses Fenster.
dock-close-window-modifier-hint = Umschalttaste halten, um dieses Fenster zu schließen.
dock-close-window-modifier-menu-hint = Umschalttaste halten oder Rechtsklick, um dieses Fenster zu schließen.
dock-close-window-disabled = Dieses Fenster enthält Ansichten, die nicht geschlossen werden können.
dock-minimize = Fenster minimieren
dock-minimize-menu-hint = Rechtsklick minimiert dieses Fenster.
dock-minimize-modifier-hint = Umschalttaste halten, um dieses Fenster zu minimieren.
dock-minimize-modifier-menu-hint = Umschalttaste halten oder Rechtsklick, um dieses Fenster zu minimieren.
