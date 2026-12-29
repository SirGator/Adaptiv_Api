# Stufe 2 in eine Rust-Anwendung einbauen

## 1. Den zugänglichen Bereich auswählen

Für ein Projekt neben `Adaptiv_api` genügt diese Abhängigkeit. Das Framework
liegt weiterhin im Nachbarordner `NERVA` von `Adaptiv_api`.

```toml
[dependencies]
autoapi = { path = "../Adaptiv_api" }
```

Der Compiler braucht eine Stelle, an der er den Rust-Code an das Makro
übergibt. Wähle **eine** der drei Varianten pro Typ.

| Bestehender Code | Einbindung |
|---|---|
| Eigenständige Datei `src/device.rs` | Im Host `mod device;` durch `autoapi::discover_file!(mod device, "src/device.rs");` ersetzen. Die Datei selbst bleibt unverändert. |
| Inline-Modul | `#[autoapi::discover]` vor `mod device { … }` setzen. |
| Ein einzelner Methodenblock | `#[autoapi::discover]` vor den betreffenden `impl` setzen. Der Typ selbst darf privat sein. |

Modulvarianten erfassen direkt enthaltene öffentliche freie Funktionen und
die einfachen `impl`-Blöcke öffentlicher, im Modul definierter, nicht generischer
Structs und Enums. Mehrere solche Blöcke desselben Typs werden zusammengeführt.
Unterverzeichnisse, Trait-Implementierungen und durch andere Makros erst
später erzeugte Methoden werden nicht durchsucht.

`discover_file!` erwartet eine UTF-8-Datei mit Endung `.rs` innerhalb des
Host-Pakets. Der Pfad ist relativ zum Ordner der `Cargo.toml`. Cargo verfolgt
die Datei als Build-Eingabe. Der Inhalt wird als Inline-Modul kompiliert.
Für verschachtelte Dateimodule, relative `include!`-Pfade oder Code, der von
genauen Quelltextpositionen abhängt, eignet sich das Attribut direkt am
jeweiligen `impl` besser.

## 2. Die Software beobachten

Der folgende Host hat zwei öffentliche Methoden und keine Zuordnungsliste.
Die geschützte Variable `locked` ist intern und besitzt keinen Getter.

```rust
use autoapi::{Discover, Policy, Survey};

#[derive(Clone, Default)]
struct Station {
    temperature_celsius: i16,
    locked: bool,
}

#[autoapi::discover]
impl Station {
    pub fn sample(&self) -> i16 {
        self.temperature_celsius
    }

    pub fn pulse(&mut self, step: u8) -> bool {
        self.temperature_celsius = 10 + 2 * i16::from(step);
        true
    }
}

fn main() -> Result<(), &'static str> {
    let mut station = Station::default();
    assert_eq!(Station::inventory().len(), 2);

    let policy = Policy::<Station>::isolated()
        .guard(|_, old, new| old.locked == new.locked);
    let mut survey = Survey::new(policy);
    for input in 17..=21 {
        let (ok, _trace) = survey.observe(&mut station, |s| s.pulse(input));
        assert!(ok);
    }

    let mut api = survey.verify(station)?;
    let effect = api.effects()[0];
    assert_eq!((effect.writer, effect.channel), ("pulse", "sample"));
    assert_eq!((effect.slope, effect.offset), (2, 10));
    assert!(api.set(effect.channel, 30));
    assert!(!api.set(effect.channel, 31));
    Ok(())
}
```

`Station::inventory()` und `device::autoapi_functions()` liefern Metadaten,
ohne Funktionen auszuführen. Erfasst werden Namen, Signaturen, Parameter,
Rückgabetypen, Rollen und im Quelltext sichtbare Feldzugriffe und Aufrufe.
Diese Abhängigkeiten können auf einem inaktiven Zweig liegen.

Mit `autoapi::observe(|| …)` zeichnet der Host tatsächliche Aufrufe auf.
`autoapi::observe_state(&mut station, &policy, |s| …)` liest zusätzlich
alle zugelassenen Getter unmittelbar vor und nach dem Code des Hosts aus.
Ein `Transition`-Ereignis gibt die Nettoänderung an.
`Change` unterscheidet isolierte Proben und übernommene Schreibzugriffe.
Ein `Call` enthält Argumente, Rückgabewert sowie die ID des übergeordneten
Aufrufs. Die Erfassung ist pro Thread auf den gewählten Aufrufbereich und
4.096 Ereignisse begrenzt. `dropped` zählt ausgelassene Ereignisse.

Spuren können sensible Werte enthalten. Sie werden weder automatisch
gespeichert noch veröffentlicht. Der Host entscheidet, wann er die
Beobachtung aktiviert. `Policy::filter` gilt für AutoAPI-Zugriffe und
Zustandsabfragen. Ein vom Host selbst aufgerufener instrumentierter Code
kann innerhalb einer Aufnahme weiterhin erscheinen. Mit `#[autoapi(skip)]`
lässt sich eine Methode vollständig aus Erfassung und Registry ausschließen.

## 3. Beobachtung, Prüfung und Rechte trennen

| Weg | Verhalten |
|---|---|
| `Policy::read_only()` oder `Policy::default()` | Nur öffentliche, zugelassene Getter werden angeboten. Kein Schreiber wird ausprobiert. |
| `Survey::new(policy)` | Nur das Programm selbst führt die beobachteten Operationen aus. Ein Vorschlag besitzt kein Aufrufrecht. |
| `survey.verify(state)` | Bei isolierter Freigabe werden ausschließlich ausreichend beobachtete Kandidaten auf Kopien geprüft. |
| `AutoApi::new(state, Policy::isolated())` | Der Host erlaubt sofortige Kalibrierung aller zugelassenen Schreiber im gewählten Bereich. |
| `AutoApi::with_adapter(state, policy, &previous)` | Alte Kontakte kommen nach Prüfung der aktuellen Rechte, Signaturen, Bedeutung und Wirkung erneut infrage. |

**Isolierte Freigabe ist nur für reine Simulationen geeignet.** Lesefunktionen
müssen nebenwirkungsfrei sein. Jede Kopie braucht unabhängigen Zustand.
Dateien, Geräte, Netzaufrufe und gemeinsam veränderbare Daten lassen sich
durch `Clone` oder eine nachträgliche Prüfung nicht zurücksetzen.
Die Methoden müssen ihre Eingaben sicher behandeln und ungeeignete Werte
ablehnen. Wenn eine isolierte Probe mit einer Rust-Panik abbricht, verwirft
AutoAPI die Kopie bei `panic = "unwind"`. Ein Build mit `panic = "abort"`
beendet in diesem Fall den Prozess. Normale, vom Host selbst ausgeführte
Aufrufe behalten ihr bisheriges Panikverhalten.

- Exakt `pub` markiert die Kandidaten im ausgewählten Bereich.
  `pub(crate)` und private Methoden bleiben außen vor.
- `#[autoapi(read_only)]` schützt einen Getter auch im isolierten Betrieb.
  Leser ohne verifizierten Schreiber bleiben ebenfalls nur lesbar.
- `Policy::filter` schränkt den Umfang vor den Aufrufen ein. Mehrere Filter
  müssen gemeinsam zustimmen.
- `Policy::guard` prüft den internen Schreibernamen sowie alten und neuen
  Zustand. Alle Regeln müssen bei jeder erfolgreichen Probe, Vorschau und
  Übernahme erfüllt sein. Sie erlauben den Schutz privater Felder, für die
  es keinen öffentlichen Getter gibt. Ungeprüfte private Änderungen sind
  für die allgemeine Verifikation unsichtbar.
- Die optionalen `#[autoapi(versions(…))]`-Angaben der Dummys schalten
  Varianten in demselben Build um. Bei einem normalen Neubau eines geänderten
  Moduls sind keine Versionslisten erforderlich.

Aktiv lernbar sind Getter `fn(&self) -> T` und Schreiber
`fn(&mut self, wert: T) -> bool` mit `i8`, `i16`, `i32`, `i64`,
`u8`, `u16` oder `u32`. Der Übergang von `i64` zum nativen Typ ist geprüft.
Einfache synchrone Funktionen mit skalaren Parametern können darüber hinaus
`f32`, `f64`, `bool` und `()` in Aufrufspuren liefern. Freie Funktionen
bleiben passiv. Weitere Signaturen, etwa `async`, generische Methoden oder
komplexe Rückgaben, liefern lediglich Metadaten. `Method::traced` zeigt,
ob eine Funktion instrumentiert wurde.

## 4. Die gelernte Wirkung beurteilen

Für einen Vorschlag braucht `Survey` einen einzelnen erfolgreichen Schreiber
und genau einen geänderten, zulässigen Kanal pro verwertbarer Operation.
Drei unterschiedliche Eingaben trainieren den lokalen NERVA-Kontakt. Zwei
weitere testen die Zuordnung und die ganzzahlige affine Transformation.
Wiederholungen, abgeschnittene Aufnahmen und Operationen mit mehreren
Schreibern zählen nicht als Belege. Widersprüche können den Kandidaten sperren.

Vor der Übernahme prüft AutoAPI die Eingaben 1 bis 16 auf jeweils frischen
Kopien. Mindestens fünf sichtbare Änderungen sind erforderlich. Eine
falsche Korrelation kann dabei auffallen. Auch jeder spätere Schreibversuch
muss den gewünschten Wert exakt erreichen und alle anderen sichtbaren Werte
erhalten. `api.effects()` zeigt die lokalen Belege. `api.describe()` enthält
ausschließlich öffentliche Kanalnamen, Typen, Revision, Rechte und Bedeutung.

Die Bedeutung beruht auf [nachvollziehbaren Regeln](../src/semantics.rs).
Beispielsweise deutet `temperature_celsius` auf Temperatur in Grad Celsius.
Die erste nichtleere Rust-Dokumentationszeile kann eine eindeutige Angabe
wie `/// Temperatur in Grad Celsius.` oder `/// Relative humidity in percent.`
liefern. Dafür steht ein begrenzter deutscher und englischer Wortschatz
zur Verfügung. AutoAPI wertet keine beliebigen Sätze aus. Der Text der
Dokumentation bleibt beim Host.
Der Name eines unmittelbar zurückgegebenen Feldes ist nutzbar. Beliebige
Felder innerhalb einer Berechnung sind kein Einheitenbeleg. Ein überprüfter
Schreiber kann eine fehlende Größe ergänzen. Seine Einheit ist nur bei einer
identischen Abbildung direkt übertragbar. Ein fehlender oder widersprüchlicher
Beleg verhindert die automatische Kopplung zwischen Programmen. Gleiche
Wertebereiche sind kein Beleg.

## 5. Zwischen Prozessen koppeln

```sh
cargo build --locked --bins
printf '%s\n' '{"op":"describe"}' | target/debug/greenhouse
target/debug/connect greenhouse --updates
```

[Bridge](../src/bridge.rs) liest über `LocalClient` die Beschreibungen zweier
vertrauenswürdiger lokaler Programme. Die Protokollbasis ist JSON pro Zeile
über Standardeingabe und -ausgabe. Für eine gemeinsame Größe muss es je
genau eine Quelle und ein beschreibbares Ziel mit bekannten, kompatiblen
Einheiten geben. Die Umrechnung erfolgt exakt und ohne Rundung. Sowohl die
Quellmessung als auch das Ergebnis müssen zum jeweiligen Rust-Typ passen.

`bridge.observe` nutzt echte Quellwerte und fordert ausschließlich Vorschauen
auf Kopien des Ziels an. Drei unterschiedliche wirksame Werte trainieren den
Kontakt, zwei weitere prüfen ihn. Sobald alle vorgeschlagenen Verbindungen
bestätigt sind, kann `bridge.transfer` einen aktuellen Wert übertragen.
Die Bridge liest den Zielwert separat zurück. `transfer_with_receipt` liefert
den tatsächlich verwendeten Quellwert und den geprüften Zielwert zusammen.
Bei abweichendem Rücklesewert oder Kommunikationsfehlern verwirft die Bridge
alle Bestätigungen. Ein bereits ausgeführter Schreibvorgang bleibt bestehen.
Vor einem erneuten Versuch den Zielzustand prüfen und neu beobachten.
Ein Prozesswechsel oder eine geänderte Beschreibung verwirft die bisherigen
Bestätigungen. Diese Freigabe ist an die Sitzung gebunden. Der lokale
[AdapterStore](../src/storage.rs) speichert nur geprüfte interne Kontakte.

Die Bridge kontrolliert ihren eigenen Ablauf. Direktzugriffe auf die
bereits vom Host freigegebenen Schreibkanäle bleiben möglich. Der lokale
Transport bietet keine Authentifizierung. Der Versuch setzt die Mitwirkung
beider Programme voraus. Beliebige fremde Binärprogramme und Netzwerkdienste
gehören zur späteren Stufe 3.
