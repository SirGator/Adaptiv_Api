# NERVA AutoAPI

AutoAPI entdeckt öffentliche Rust-Funktionen in einem vom Host gewählten
Modul. NERVA lernt aus beobachteten Zustandsänderungen, welcher Schreiber
welchen Messwert beeinflusst. Der Host bestimmt, welche Aufrufe und
Nebenwirkungen zulässig sind. Die Bibliothek arbeitet unabhängig von ARCS.

Für die folgenden Befehle braucht man Cargo und den lokalen Framework-Ordner
`../NERVA`. Alle Befehle laufen in `Adaptiv_api`.

## Externe Programme und Geräteadapter

[autoapi-link](docs/adapters.md) verbindet zwei lokale Programme über JSON Lines.
Das Beispiel koppelt einen Python-Sensor mit einem simulierten Roboterantrieb.
Beide laufen ohne Rust-Abhängigkeit. Standardmäßig bleibt es bei der Vorschau.
Für laufende Dienste gibt es den optionalen [HTTP-Adapter](docs/adapters.md#laufende-dienste-über-http-und-https).
[Strukturierte Befehle](docs/adapters.md#strukturierte-befehle) unterstützen Texte, Listen und verschachtelte Parameter.
Die [strukturierte Kopplung](docs/adapters.md#strukturierte-kopplung) ordnet
beispielsweise die Wegpunkte eines Planers dem Vorschau-Befehl eines
Roboter-Simulators zu und rechnet Millimeter in Meter um.

## Stufe 2 · Funktionen ohne Registrierungsliste entdecken

```sh
cargo run --locked --example discovery
```

[Das Beispiel](examples/discovery.rs) bindet ein
[gewöhnliches Rust-Modul](examples/device/station.rs) mit einer Zeile ein.

```rust,ignore
autoapi::discover_file!(mod device, "examples/device/station.rs");
```

AutoAPI erfasst auch die freie Funktion `get_temperature() -> f64`.
Beim Aufruf von `pulse(4)` sieht es den verschachtelten Aufruf von `sample()`
und die Änderung von 0 auf 18. Aus fünf weiteren Aufrufen des Programms
entsteht ein Vorschlag. Die anschließende Prüfung auf 16 unabhängigen Kopien
bestätigt die Beziehung **sample = 2 × Eingabe + 10**. Der Sollwert 30 ist
erreichbar, 31 wird abgelehnt. `status` bleibt nur lesbar.

Für eigenen Code genügt auch `#[autoapi::discover]` an einem `impl` oder
Inline-Modul. Die [Anleitung für Hosts](docs/entdeckung.md) beschreibt
die Freigaben, unterstützten Signaturen, Beobachtungen und Grenzen.
Das reine Hinzufügen der Cargo-Abhängigkeit kann keine fremden Rust-Module
instrumentieren.

## Zwei Programme koppeln und im Betrieb aktualisieren

```sh
cargo build --locked --bins
target/debug/connect greenhouse --updates
target/debug/connect mixer --updates
```

Der [Client](src/bin/connect.rs) startet einen [Sensor](src/bin/sensor.rs)
und ein Zielprogramm als getrennte lokale Prozesse. Er kennt die Steuerbefehle
der Simulation für den nächsten Messwert und den Versionswechsel.
Die Kanäle, Zuordnungen und Umrechnungen erhält er über AutoAPI.
Die gleiche `Bridge` begleitet alle drei Durchläufe.

| Sensor | Gewächshaus | Ergebnis nach Prüfung und Rücklesen |
|---|---|---|
| V1 mit Fahrenheit und Prozent | V1 | 95 °F ergeben 35 °C, 60 % Luftfeuchtigkeit bleiben 60 % |
| V2 mit neuen Namen, Typen und Einheiten | V2 mit geänderten Schreibern | 25 °C bleiben 25 °C, 500 ‰ ergeben 50 % |
| V3 mit zwei Temperaturquellen | V2 | Temperatur bleibt unverändert, 400 ‰ ergeben 40 % |

Helligkeit und Luftfeuchtigkeit durchlaufen dieselben Prozentwerte.
Die Helligkeit wird weder an die Luftfeuchtigkeit noch an die Lautstärke
des Mischpults gekoppelt. Beim Mischpult gibt es in allen drei Durchläufen
null Übertragungen. Die Bedeutung stammt aus einem
[begrenzten Wortschatz und expliziten Einheiten](src/semantics.rs).
Die neuronalen Kontakte entstehen durch Beobachtung. Eine inhaltliche
Gleichwertigkeit beliebiger Funktionen lässt sich daraus nicht ableiten.

## Getrennte Builds von zwei aktualisierbaren Programmen

```sh
cargo run --locked --example releases
```

Der [Versuch mit getrennten Builds](examples/releases.rs) kompiliert sechs
festgelegte Versionen von [Mischpult](src/bin/mixer.rs) und
[Gewächshaus](src/bin/greenhouse.rs). Er startet die Programme nacheinander
und verwendet für beide denselben Rust-Client. Der Client fragt die
veröffentlichten Funktionen ab, setzt über die gefundenen Schreiber den
Testwert 10 und liest die Werte zur Kontrolle zurück. Die Kanalnamen erhält
er aus `discover`. Die beiden Programme sind lokale Simulationen.

| Stand | Mischpult | Gewächshaus |
|---|---|---|
| V1 | Lautstärke in Zweierschritten und Balance | Luftfeuchtigkeit in Fünferschritten und Temperatur |
| V2 | Feinere Lautstärke, invertierte Balance und neuer Bassregler | Feinere Luftfeuchtigkeit, umgekehrte Temperaturskala und neue Lüftung |
| V3 | Fehlerhafter Schreiber ändert zwei Kanäle | Fehlerhafte quadratische Lüftungskennlinie |
| V4 | Neuer Bassschreiber mit umgekehrter Skala | `motor` behält seinen Namen und wechselt von Zehner- auf Zweierschritte |
| V5 | Neuer Hallregler `reverb` | Neue Beschattung `shade` |
| V6 | Hall nur noch lesbar | Beschattung nur noch lesbar |

Die Varianten stammen aus demselben Quellstand. Das Beispiel setzt
`NERVA_DUMMY_REVISION` ausschließlich beim jeweiligen Cargo-Build. Diese
Programme lehnen Versionswechsel per JSON oder Startargument ab. Der
Versuch verwendet ein temporäres Verzeichnis unter `target/releases-test`
für die Binärkopien und Adapter. Die Build-Artefakte bleiben als Cargo-Cache
erhalten. Bei V3 prüft der Versuch die Ablehnung und den unveränderten
Dateiinhalt und startet anschließend die gespeicherte V2-Binärdatei erneut.

### Messwerte pro Programm

| Wechsel | Übernommen | Neu gelernt | Hinzugefügt | Schreibpfade entfernt | NERVA-Lernschritte | Prüfaufrufe |
|---|---:|---:|---:|---:|---:|---:|
| Erststart V1 | 0 | 0 | 2 | 0 | 6 | 32 |
| V1 → V2 | 0 | 2 | 1 | 0 | 9 | 48 |
| V2 nach abgelehnter V3 | 3 | 0 | 0 | 0 | 0 | 48 |
| V2 → V4 | 2 | 1 | 0 | 0 | 3 | 48 |
| V4 → V5 | 3 | 0 | 1 | 0 | 3 | 64 |
| Neustart V5 | 4 | 0 | 0 | 0 | 0 | 64 |
| V5 → V6 | 3 | 0 | 0 | 1 | 0 | 48 |

Ein Lernschritt entspricht hier einem Aufruf von `Coupling::observe_change`. Jeder
neue oder veränderte Schreibpfad benötigt drei davon. Auch übernommene
Pfade durchlaufen bei einem Update die vollständige Prüfung. Die Zahlen
messen Lernarbeit und Prüfaufrufe, keine Laufzeitbeschleunigung.

### Einzelne Programmversion ansprechen

```sh
cargo build --locked --bins
target/debug/probe target/debug/greenhouse -- --revision 5
target/debug/probe target/debug/greenhouse 72 vent -- --revision 4
target/debug/probe target/debug/mixer 70 reverb -- --revision 5
```

Die Argumente nach `--` gehen direkt an das Programm. Ohne Wert liest
`probe` die verfügbaren Kanäle aus. Bei mehreren Lesern muss ein
Schreibauftrag den gewünschten öffentlichen Kanal benennen. Die Lüftung
erreicht 72 in V4. In V2 sind nur Vielfache von 10 möglich.

## Experiment 01 · Binäre Kanalzuordnung

Das Root-Paket `autoapi` exportiert die Forschungs-API von `autoapi-learning`.

```sh
cargo test --workspace
cargo run --example coupling
```

Hypothese: Wenn jede Quelle einzeln mit genau einem festen Ziel aktiviert
wird, entsteht nach drei vollständigen Durchläufen eine stabile Permutation.
Der Test prüft alle sechs Permutationen für drei Quellen. Die Prüfung
erlaubt dabei alle Paare. Erst anschließend vergleicht der Test die gelernte
Reihenfolge mit der erwarteten.

Jeder Aufruf von `observe` liefert zwei vollständige binäre Aktivitätsvektoren.
Inaktive Quellen liefern keine Evidenz. Für aktive Quellen erzeugt Koinzidenz
einen Kontakt. NERVAs `ContextContact` aktualisiert ihn lokal. Nach drei
Treffern ist er geschützt. Ein Widerspruch stellt ihn infrage, ein zweiter
in Folge entfernt ihn. AutoAPI verwaltet Aufbau und Abbau in einer dünn
besetzten Tabelle. Es findet keine Simulation eines spikenden Netzwerks statt.

`verify` fordert pro Quelle genau einen geschützten Kontakt ohne konkurrierende
Kandidaten, eindeutige Ziele und die Zustimmung einer unabhängigen Prüffunktion.
Die unveränderliche Kopie `Mapping` erlaubt ausschließlich das Nachschlagen
von Zielindizes. Unbekannte Quellen ergeben `None`.

Im Beispiel entsteht [1, 0]. Ein widersprüchliches Signal blockiert eine
neue Freigabe. Die alte Kopie bleibt lesbar. Nach wiederholter Umstellung
entsteht [0, 1], die der ursprüngliche Vertrag ablehnt. Erst ein explizit
geänderter Prüfvertrag akzeptiert sie.

Die drei Treffer sind eine vorgegebene Schwelle. Der Versuch belegt weder
Robustheit bei realem Rauschen noch semantische Gleichwertigkeit. Dauerhaft
gleichzeitig aktive Kanäle können ununterscheidbar bleiben. Als Nächstes
sind Störrate, Fehlfreigaben, Erholungsdauer und unveränderte Nachbarkanäle
bei partieller Umbelegung systematisch zu messen.

## Zielarchitektur und Reihenfolge

1. **AP01–05** · NERVA lernt und konsolidiert die Kanalzuordnung. Das
   [Rust-Makro](crates/autoapi-macros/src/lib.rs) erzeugt die Registry.
   [Discovery](src/discovery.rs) prüft den gewählten Umfang und
   [Survey](src/survey.rs) lernt aus Aufrufen des Hosts.
   Nur neue oder veränderte lokale Schreibpfade benötigen neues Training.
2. **AP06–07** · `verification` prüft Zuordnungen, Transformationen, Eingaben
   und Ausgaben deterministisch. `storage` versioniert geprüfte Strukturen.
   `runtime` darf nur für die aktuelle Host-Version gültige Adapter aufrufen.
   Lese- und Schreibrechte bleiben getrennt und ausschließlich beim Host.
   Fehlgeschlagene Kandidaten ersetzen keine gültige Version.
3. **AP08–10** · `protocols` ergänzt REST, automatische Beschreibung, MCP
   und gRPC. Normale Anfragen lesen nur geprüfte Zuordnungen.
4. **AP11–12** · Optionaler externer Dienst und spätere ARCS-Integration.

Geplant sind Adaptive für lokale Änderungen an Kandidaten, Frozen für
unveränderlichen Betrieb, Discovery für reine Analyse und Verification für
die Prüfung bestehender Zuordnungen. Der Prototyp unterstützt lokale Prozesse
und optionale Persistenz. Konfigurierbare Betriebsmodi und Netzwerkdienste stehen aus.

## Experiment 02 · Zwei Programme mit demselben Client ansprechen

```sh
cargo build --bins
target/debug/probe target/debug/lamp
target/debug/probe target/debug/lamp 42
target/debug/probe target/debug/counter 42
```

Jeder Aufruf startet einen neuen lokalen Prozess mit eigenem Zustand.
Ohne Wert liest der Client nur. Mit Wert fordert er ausdrücklich einen
Schreibzugriff an und liest anschließend zur Kontrolle erneut.
Die Lampe ist eine Simulation mit einem Wertebereich von 0 bis 100.

Der Host gibt bestehende Rust-Funktionen einmalig frei, z. B. mit
`autoapi::expose!(read [brightness], write [dim])?`. Der Rückgabewert
stellt mit `serve` eine JSON-Schnittstelle über zwei Streams bereit.
Ein Beispiel für die automatisch beantwortete Anfrage ist
`{"op":"discover"}`. Pro Zeile wird eine Anfrage verarbeitet.

In diesem einfachen Versuch kennt der Client keine Funktionsnamen.
Er sucht genau einen Leser `fn() -> i64` und optional einen
Schreiber `fn(i64) -> bool`. Fehlende oder mehrdeutige Rollen sperren
den jeweiligen Aufruf. Die Signaturen allein beweisen keinen inhaltlichen
Zusammenhang. Nur für vertrauenswürdige lokale Programme verwenden, bei
denen beide Funktionen denselben Wert betreffen. Die Kontrolle nach dem
Schreiben kann eine Änderung nicht rückgängig machen.

Dieser einfache Versuch verwendet die Signaturen. Ab Experiment 03
wertet NERVA beobachtete Kanaländerungen aus.

## Experiment 03 · NERVA im laufenden Programm

```sh
cargo build --bins
target/debug/probe target/debug/panel
target/debug/probe target/debug/panel 1700 rpm
target/debug/probe target/debug/panel 42 brightness
```

Am [Panel](src/bin/panel.rs) erfasst `#[autoapi::discover]` die öffentlichen
Methoden. Der Host erlaubt isolierte Proben mit `Policy::isolated()`.
Der Client wählt den gewünschten Messwert. Nur der Host kennt die internen
Schreiber.

Bei der Kalibrierung testet der Host je Schreiber alle Eingaben 1 bis 16
auf frischen Zustandskopien. Mindestens fünf akzeptierte Eingaben müssen
sichtbare Änderungen liefern. Bei einem neuen Pfad trainieren die ersten
drei Änderungen NERVA. Die übrigen Änderungen prüfen die Zuordnung.
Für die ganzzahlige affine Umrechnung bestimmt AutoAPI Steigung und
Achsenabschnitt aus den ersten zwei Änderungen. Alle akzeptierten Eingaben
müssen zur Umrechnung passen. Das schließt akzeptierte Aufrufe ein,
die den Ausgangswert bereits vorfinden.

Im Panel ergibt sich für beta die Drehzahl 100 × x + 500. Der Sollwert
1700 erfordert somit 12. Für alpha entspricht die Helligkeit 2 × x.
Nicht exakt darstellbare Werte wie 1750 U/min werden abgelehnt. Jede
Änderung wird vor Übernahme auf einer Kopie ausgeführt und gegen alle
sichtbaren Werte geprüft. Das Mapping bleibt bis zum Prozessende fest.

**Nur für vollständig isolierte Simulationen.** Clone garantiert keine
Isolation. Alle Methoden müssen für ihre Eingaben sicher sein und dürfen
weder Geräte noch Dateien, globale oder geteilte Zustände verändern.
Verdeckte Zustandsänderungen werden nicht erfasst. Die Stichproben
beweisen keine allgemeine Linearität und keine semantische Gleichwertigkeit.
Außerhalb des Prüfbereichs kontrolliert AutoAPI jeden konkreten Schreibversuch
an einer Kopie. Mehrparametrige und nichtlineare Transformationen stehen aus.

## Experiment 04 · Schnittstellen im laufenden Prozess wechseln

```sh
cargo run --locked --quiet --bin mixer
```

Jede Zeile einzeln eingeben. Strg+D beendet die Sitzung.

```jsonl
{"op":"discover"}
{"op":"write","name":"set_volume","value":42}
{"update":2}
{"update":3}
{"op":"status"}
{"update":4}
{"op":"status"}
{"op":"read","name":"volume"}
{"update":5}
{"op":"write","name":"set_reverb","value":70}
{"update":6}
{"op":"write","name":"set_reverb","value":12}
{"op":"read","name":"reverb"}
```

V3 wird abgelehnt. V2 bleibt aktiv und der Wechsel zu V4 erhält die
Lautstärke 42. Nach dem Wechsel zu V6 wird der Schreibversuch auf 12
abgelehnt. Der Hallwert bleibt bei 70. Die gleiche Bedienung funktioniert
für `cargo run --locked --quiet --bin greenhouse` mit dessen Kanalnamen.

`discover` zeigt den aktuellen Vertrag. `status` zeigt die aktive Version
und die letzte erfolgreiche Kalibrierung. Die Listen `reused`, `retrained`,
`added` und `removed` beziehen sich auf Schreibpfade. `read_only` enthält
aktuell nur lesbare Kanäle. `probe_calls` zählt Schreiberaufrufe auf Kopien
und `learning_frames` zählt NERVA-Lernschritte. Normale Anfragen und die
erneute Auswahl der aktiven Version lassen diesen Bericht unverändert.

Der Versionswechsel läuft synchron. Der Dummy kopiert den Programmzustand
und wählt die freigegebene Revision. AutoAPI prüft den Kandidaten separat und
tauscht ihn erst nach erfolgreicher Verifikation und gegebenenfalls
Speicherung aus. Beim Rückwechsel bleiben Zustandswerte im Prozess erhalten.
Ein Wert außerhalb der alten Schrittweite lässt sich dort weiterhin lesen.

## Experiment 05 · Selektive Adaption und Persistenz

```sh
printf '%s\n' '{"op":"status"}' | target/debug/greenhouse --revision 2 --store target/adapters
printf '%s\n' '{"op":"status"}' | target/debug/greenhouse --revision 4 --store target/adapters
printf '%s\n' '{"op":"status"}' | target/debug/greenhouse --revision 4 --store target/adapters
```

Bei anfangs leerem Speicher ergeben die drei Starts 9, 3 und 0 Lernschritte.
Ohne `--store` werden keine Adapterdateien geschrieben. Jeder neue Prozess
startet mit dem Standardzustand des Dummys. Die Version bestimmt der Host
über den Build oder `--revision`. Standardmäßig startet die Simulation mit V1.

[AdapterStore](src/storage.rs) speichert je Anwendung den letzten geprüften
Stand als `<programm>.adapter.json` mit Formatversion 2, Programmkennung,
Revision, Kanalnamen, geschützten NERVA-Kontakten und Umrechnungen.
Bei der automatischen Erfassung enthält `schema` zusätzlich beide Signaturen
und die aus den Methoden abgeleiteten Bedeutungen. Einträge aus Format 1
werden eingelesen und bei der ersten automatischen Erfassung neu gelernt.
Ältere Programmstände können Dateien aus Format 2 nicht lesen.
`accepted_mask` vermerkt für die 16 Probewerte die Zustimmung des Schreibers.
Funktionszeiger, Berechtigungen und Anwendungsdaten werden nicht gespeichert.
Eine Sperrdatei schließt weitere kooperierende Schreiber für diese Anwendung aus.
Der Austausch erfolgt per temporärer Datei im selben Verzeichnis. Ein Fehler
beim Laden oder Speichern lässt die bisherige Datei bestehen. Nur ein
vertrauenswürdiges lokales Verzeichnis verwenden.

[AutoAPI](src/adaptive.rs) sucht frühere Kontakte über die Namen des
Lesers und des Schreibers. Die Position der Methoden darf sich ändern.
[Die Verifikation](src/evidence.rs) prüft die beobachteten Werte, die
Akzeptanz der Testeingaben und alle sichtbaren Nebenwirkungen. Ein passender
geschützter Kontakt wird übernommen. Wenn Name, Signatur, Bedeutung oder Verhalten abweichen,
entsteht ein neuer Kandidat. Eine abschließende Prüfung fordert eine
eindeutige Zuordnung aller Schreibpfade. Ein entfernter Schreiber kann durch
einen gespeicherten Kontakt keine Berechtigung erlangen.

### Stufe 1 · Manuelle Registrierung

```rust,ignore
let host = autoapi::adaptive_host!(
    state, Greenhouse,
    read [temperature, humidity, vent],
    write [spray, motor, thermostat],
    read_only [shade],
    previous = &previous_adapter
)?;
```

`read` benennt die Messwerte für die Zuordnung zu den explizit freigegebenen
Schreibern. Beide Listen müssen gleich lang sein. Eine reine Leseoberfläche
kann der Host mit `adaptive_host!(state, Greenhouse, read_only [temperature, humidity])`
registrieren. `read_only` bleibt außerhalb des
Lernnetzes. Die Simulation verlangt, dass diese Werte bei jedem Schreibzugriff
unverändert bleiben. `previous` ist beim ersten Start optional. Ein
kompilierbares Minimalbeispiel steht in [src/lib.rs](src/lib.rs).

### Reproduzierbare Prüfungen

```sh
cargo test --locked --workspace
cargo test --locked --test updates -- --nocapture --test-threads=1
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Die Tests für [Erfassung](tests/discovery.rs), [bestehende Rust-Dateien](tests/module_file.rs),
[Beobachtung](tests/survey.rs) und [Prozesskopplung](tests/bridge.rs)
prüfen unter anderem irreführende Korrelationen, gesperrte Nebenwirkungen,
mehrdeutige Einheiten und den Widerruf von Freigaben nach einem Update.

Die [Prozesstests](tests/updates.rs) prüfen alle 50 geordneten Versionspaare
von V1, V2, V4, V5 und V6 beider Dummys einschließlich identischer Versionen.
V3 wird separat als Fehlerfall geprüft. [Speichertests](tests/storage.rs)
decken Neustarts, falsche Skalierungen, beschädigte Dateien, konkurrierende
Zugriffe und fehlgeschlagene Speicherungen ab.

Der wiederholte Wechseltest prüft außerdem für jedes Programm, jeden der
vier Kanäle und jeden funktionierenden Stand alle ganzzahligen Sollwerte
von −60 bis 120. Das ergibt 7.240 Schreibversuche. Der Test vergleicht
Zustimmung, Ablehnung und Rücklesewerte mit einem unabhängigen Sollmodell.
Je Durchlauf versucht er zusätzlich, die fehlerhafte V3 zu aktivieren.
# Adaptiv_Api
