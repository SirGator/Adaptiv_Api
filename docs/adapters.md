# Externe Adapter

Ein Adapter übersetzt die Schnittstelle eines Systems ins gemeinsame Protokoll.
Er kann Teil der Anwendung sein oder als eigener Prozess auf einem Rechner
neben einem Gerät laufen. Nur die Bridge benötigt NERVA. Für eine neue
Kombination vorhandener Adapter ist kein eigener Verbindungscode nötig,
sofern beide dieselbe unterstützte Größe eindeutig beschreiben.

## Versuch mit Python 3

Aus dem Projektordner starten. Der erste Aufruf prüft die Kopplung, der
zweite überträgt nach erneuter Prüfung einen Wert an eine Simulation.

```sh
cargo build --locked --bin autoapi-link
target/debug/autoapi-link python3 examples/robot.py sensor -- python3 examples/robot.py simulator
target/debug/autoapi-link --send wheel_rpm python3 examples/robot.py sensor -- python3 examples/robot.py simulator
cargo test --locked --test link -- --ignored
```

Das erste einzelne `--` trennt die beiden Programme samt Argumenten.
Der Sensor liefert bei jedem Lesen einen neuen Beispielwert. Nach fünf
wirksamen Vorschauen wird bei Freigabe der sechste Wert (60 U/min)
übertragen und zurückgelesen. Beim Prozessende verfällt der simulierte Zustand.

## Eigenes Programm anbinden

Pro Zeile auf stdin genau eine JSON-Anfrage lesen, genau eine JSON-Antwort
auf stdout schreiben und sofort flushen. Logs gehören auf stderr.
Bei EOF beenden. [Python-Beispiel](../examples/robot.py) und
[Rust-Protokoll](../src/native.rs) zeigen die Nachrichten.

| Anfrage | Antwort |
|---|---|
| `{"op":"describe"}` | `{"channels":[...]}` mit stabilen Kanalbeschreibungen |
| `{"op":"read","name":"wheel_rpm"}` | `{"value":10}` mit aktuellem ganzzahligem Wert |
| `preview` mit vollständigem `channel` und `value` | `{"effect":{"name":"motor_rpm","before":0,"after":10}}` ohne Zustandsänderung |
| `deliver` mit denselben Feldern | Tatsächlicher Effekt im gleichen Format |

Bei Ablehnung mit `{"error":"rejected"}` antworten. Das Ziel muss bei
beiden Operationen die aktuelle Kanalbeschreibung, Berechtigung und Grenzen
selbst prüfen. Bei Vertragsänderungen die Revision ändern.
Die [Größen und Einheiten](../src/semantics.rs) sind derzeit fest vorgegeben.

## Grenzen

Nur vertrauenswürdige lokale Programme starten. Die Bridge kann die
Nebenwirkungsfreiheit einer fremden Vorschau nicht erzwingen. Sie wartet
synchron ohne Antwortzeitlimit und prüft maximal 20 Beobachtungsrunden
mit 100 ms Pause. Alle vorgeschlagenen Paare müssen je fünf verschiedene
wirksame Werte erreichen. Konstante Quellen können die Freigabe verhindern.
Der Versuch ist keine Echtzeitsteuerung. Reale Antriebe sind nicht getestet.

## Laufende Dienste über HTTP und HTTPS

Der optionale Prozess `autoapi-http` funktioniert auf beiden Seiten von
`autoapi-link`. Er übersetzt jede lokale JSON-Zeile in einen POST an eine
feste URL. Ein bestehender Dienst braucht dafür einen AutoAPI-Endpunkt.

Im ersten Terminal die Simulation starten und bis zum Ende laufen lassen.

```sh
cargo build --locked --features http --bins
python3 examples/robot.py simulator --http 8765
```

Im zweiten Terminal zuerst die Vorschau testen. Der zweite Aufruf erlaubt
die einmalige Übertragung von wheel_rpm an den simulierten Motor.

```sh
target/debug/autoapi-link python3 examples/robot.py sensor -- target/debug/autoapi-http http://127.0.0.1:8765/autoapi
target/debug/autoapi-link --send wheel_rpm python3 examples/robot.py sensor -- target/debug/autoapi-http --allow-delivery http://127.0.0.1:8765/autoapi
cargo test --locked --features http --test http -- --include-ignored
```

Der Simulator behält seinen Zustand bis zum Beenden mit Strg+C.
Der Adapter blockiert direkte `write`-Anfragen immer. Nur mit
`--allow-delivery` leitet er `deliver` und ausführende `call`-Anfragen weiter. Der Dienst muss jede
Anfrage selbst autorisieren. Die Optionen gelten nur für den Client.

### HTTP-Vertrag

- Der Body enthält ein AutoAPI-JSON-Objekt. Antworten benötigen HTTP 200,
  ein JSON-Objekt unter 1 MiB und den Header `X-AutoAPI-Instance`.
- Das erste `describe`, `commands` oder `describe_structured` darf ohne Instanzkennung erfolgen. Der Dienst
  erzeugt bei jedem Start eine neue Kennung und prüft bei Folgeanfragen
  den vom Adapter zurückgesendeten Header vor jeder Wirkung. Bei Abweichung
  antwortet er mit HTTP 409. Die Kennung dient allein der Neustarterkennung.
- Bei Transportfehlern, ungültigen Antworten oder Instanzwechsel endet die
  Sitzung. Die Kopplung muss neu gestartet werden. Nach einem Timeout kann
  eine Änderung bereits erfolgt sein. Vor erneutem Senden Zustand prüfen.
- Pro Anfrage gelten fünf Sekunden Timeout. Keine automatischen Wiederholungen,
  Weiterleitungen oder Systemproxies. HTTP ist auf 127.0.0.1 und [::1]
  begrenzt. Andere Ziele erfordern HTTPS. Eine Client-Authentifizierung ist
  noch nicht implementiert. Den Python-Testserver nur lokal verwenden.

## Strukturierte Befehle

Ein Host kann über `commands` benannte Befehle mit Revision sowie Eingabe-
und Ausgabeschema veröffentlichen. Die Auswahl erfolgt ausdrücklich über
den Namen. Die lernende Bridge arbeitet weiterhin mit ganzzahligen Kanälen.

```sh
cargo build --locked --bin autoapi-call
target/debug/autoapi-call -- python3 examples/robot.py simulator
route='{"label":"Halle A","points":[{"x":1.5,"y":0},{"x":3,"y":2}],"reverse":true,"rpm":25}'
target/debug/autoapi-call route "$route" -- python3 examples/robot.py simulator
target/debug/autoapi-call --execute route "$route" -- python3 examples/robot.py simulator
```

Der Simulator zählt die Wegpunkte und setzt bei Ausführung die Drehzahl
auf −25 U/min. Er simuliert keine Fahrt. Über HTTP kann man hinter dem
Trennzeichen stattdessen den laufenden Dienst per Adapter ansprechen.

```sh
target/debug/autoapi-call --execute route "$route" -- target/debug/autoapi-http --allow-delivery http://127.0.0.1:8765/autoapi
```

- `{"op":"commands"}` liefert `{"commands":[...]}`. Jeder Eintrag enthält
  `name`, `revision`, `input` und `output`. Namen müssen eindeutig sein.
- Die Typen sind `"bool"`, `"integer"` (i64), `"number"`, `"text"`,
  `{"list":"number"}` und beispielsweise `{"object":{"x":"number"}}`.
  Listen und Objekte dürfen verschachtelt sein. Alle Felder sind Pflicht,
  zusätzliche Felder und null sind unzulässig. Das gesamte Anfrageformat
  inklusive Schema und Zeilenende bleibt auf 4096 Bytes begrenzt.
- `call` enthält den vollständigen Eintrag als `command`, die Eingabe
  als `args` und das Pflichtfeld `execute`. Die Antwort hat die Form
  `{"result":{"executed":false,"value":...}}`. Der Client prüft Phase und Typ.
- Vor der Ausführung fordert der Client eine Vorschau an und prüft erneut
  den Katalog. Der Host muss selbst Schema, aktuelle Revision, Freigabe und
  Wertebereiche vor jeder Wirkung prüfen. Vorschauen dürfen nichts verändern.
  Die Antwort ist kein unabhängiges Rücklesen. Fehler nach der Ausführung
  machen den Befehl nicht rückgängig.

## Strukturierte Kopplung

Der Planer veröffentlicht Routen mit Wegpunkten in Millimetern. Der Simulator
erwartet Meter. Beide verwenden dasselbe Koordinatensystem. Die Kopplung
ordnet die Felder nach ihren angegebenen Bedeutungen zu und ergänzt Drehzahl
und Fahrtrichtung aus den expliziten Parametern.

```sh
cargo run --locked --bin autoapi-structured-link -- \
  --params '{"rpm":25,"reverse":false}' \
  python3 examples/planner.py -- python3 examples/robot.py simulator
```

In drei Vorschauen meldet der Simulator die interpretierten Argumente zurück.
Die erste Route beginnt bei `(1.5, 0.25)` Metern. Der Motorzustand wird
dabei nicht verändert. Für einen laufenden Simulator kann das Programm rechts
vom Trennzeichen auch `target/debug/autoapi-http http://127.0.0.1:8765/autoapi`
sein. Hierfür den HTTP-Adapter wie oben bauen und den Simulator starten.

- `describe_structured` liefert `{"structured":{"sources":[...],"targets":[...]}}`.
  Quellen veröffentlichen `name`, `revision`, `meaning` und `output`.
  Ziele veröffentlichen `command`, `meaning` und `input`.
  Die [Schemas des Planers](../examples/planner.py) und
  [des Simulators](../examples/robot.py) zeigen den vollständigen Vertrag.
- `read_structured` fordert mit `name` und `revision` ein aktuelles
  `structured_value` an. Der Host prüft die Revision. Anzeige- und
  Feldnamen dürfen abweichen. Die Bedeutungskennungen müssen übereinstimmen.
  Für Längen müssen auch die Kennungen des Koordinatensystems übereinstimmen.
- Die Bridge erwartet genau ein passendes Paar. Fehlende Argumente auf
  oberster Ebene können über `--params` ergänzt werden. Widersprüche,
  Mehrdeutigkeiten und abweichende Vorschauantworten führen zum Abbruch.
  Ändert sich einer der Kataloge während der Prüfung, verfällt das Ergebnis.
  Der nächste Aufruf ermittelt die Zuordnung aus den aktuellen Katalogen.
- Der Vorschau-Befehl verwendet für die Antwort dieselbe Form wie für
  die Eingabe und meldet darin die vom Ziel interpretierten Argumente.
  Die Bridge vergleicht diese mit den erwarteten Werten. Die strukturierte
  Kopplung führt keine Befehle aus und setzt vertrauenswürdige Hosts voraus.
