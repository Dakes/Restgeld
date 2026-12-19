<p align="center">
  <img src="packaging/restgeld.svg" width="80" alt="">
</p>

<h1 align="center">restgeld</h1>

<p align="center">
  <b>Wie viel Geld kann ich jetzt ausgeben oder anlegen, ohne dass es später eng wird?</b><br>
  Eine schnelle, private Desktop-App, die deinen Kontostand ein Jahr im Voraus berechnet.
</p>

<p align="center"><a href="README.md">English</a> | Deutsch</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/de/overview-dark.png">
    <img width="50%" alt="Die Übersicht: 5 370 € frei verfügbar, das Verlaufsdiagramm mit echter Vergangenheit und Vorhersage-Spanne, die nächsten 30 Tage" src="docs/screenshots/de/overview-light.png">
  </picture>
</p>

restgeld holt die Buchungen deines Kontos per FinTS selbst bei deiner Bank ab (oder liest die
Kontoauszüge, die du im Online-Banking exportierst), findet alles, was wiederkehrt (Gehalt, Miete,
Abos, der Wocheneinkauf), ergänzt, was du schon kommen siehst, und berechnet deinen Kontostand für
die nächsten 12 Monate. Die große Zahl beantwortet eine Frage:
Wie viel ist frei verfügbar, ohne dass du unter deinen eigenen Puffer rutschst, auch im
vorsichtigen Fall?

- **Schnell.** Native Rust-App, von der Grafikkarte gezeichnet. Jeder Klick wirkt sofort, und die
  ganze Analyse von 10.000 Buchungen läuft in rund 25 ms neu.
- **Privat.** Alles bleibt auf deinem Rechner, auf Wunsch mit Passwort verschlüsselt. Kein
  Server, kein Konto, keine Telemetrie; die einzige Verbindung, die restgeld aufbaut, geht zu
  deiner Bank.
- **Ehrlich mit Unsicherheit.** Du siehst den erwarteten Kontostand und eine Spanne von vorsichtig
  bis gut. „Frei verfügbar“ rechnet immer mit der vorsichtigen Linie.
- **Du hast das letzte Wort.** Die Erkennung macht Vorschläge; du bestätigst, verwirfst,
  bearbeitest oder fasst zusammen, und restgeld merkt sich deine Entscheidungen.

> [!NOTE]
> Getestet ist restgeld bisher nur mit der GLS Bank, per Banksync und mit Export-Dateien. Der
> Banksync spricht FinTS, Export-Dateien sind CAMT.052 oder CAMT.053, alles Standards, daher
> sollten andere deutsche Banken ebenso funktionieren; siehe [Banken](#banken).

## Ein kurzer Rundgang

### Übersicht

„Frei verfügbar“ mit dem Satz, der es erklärt, dazu der Kontostand heute, der tiefste Punkt und
wo du in 12 Monaten stehst. Das Diagramm zeigt die echte Vergangenheit neben der Vorhersage und
deinem Puffer. Darunter: was in den nächsten 30 Tagen fällig wird.

### Erkannt: wiederkehrende Zahlungen, für dich gefunden

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/de/detected-dark.png">
    <img width="50%" alt="Erkannte Umsätze: Karten mit Rhythmus, Betragsverlauf, Konfidenz und Knöpfen zum Bestätigen oder Verwerfen" src="docs/screenshots/de/detected-light.png">
  </picture>
</p>

restgeld findet in deinem Verlauf feste Serien (Miete, Gehalt, Versicherungen, Abos) und
Ausgabegewohnheiten (Supermarkt, Tanken), jeweils mit Rhythmus, Konfidenz und den Buchungen,
auf denen die Erkennung beruht. Bei Gewohnheiten wählst du, ob die Vorhersage mit dem
Durchschnitt oder vorsichtig rechnet.

- Bestätigen mit ✓, verwerfen mit ✗; fünf Sekunden lang kannst du es rückgängig machen.
- Name, Rhythmus, Tag oder Betrag bearbeiten; zwei Ausgabegruppen zu einer zusammenfassen.
- Preisänderungen und beendete Abos fallen auf, und mehrere Abos, die du über einen Dienst wie
  PayPal bezahlst, bleiben getrennt.
- Im Modus „Automatisch“ zählt Erkanntes sofort mit; im Modus „Nur nach Bestätigung“ zählt nur,
  was du bestätigt hast (und was sicher ist).

### Geplant: was deine Bank noch nicht wissen kann

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/de/planned-dark.png">
    <img width="50%" alt="Geplante Einträge: eine jährliche Kfz-Versicherung, eine Nebenkosten-Nachzahlung als Spanne, ein Urlaub" src="docs/screenshots/de/planned-light.png">
  </picture>
</p>

Einmalig, wiederkehrend oder als **Spanne**, wenn du es nur ungefähr weißt: „zwischen 200 und
600 €, irgendwann von März bis Mai“. Bis die echte Buchung da ist, rechnet „Frei verfügbar“ mit
dem ungünstigsten Fall. Kommt sie an, schlägt restgeld sie als passende Buchung vor, und ein
Klick hakt den Eintrag ab.

### Umsätze: jede Buchung, durchsuchbar

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/de/transactions-dark.png">
    <img width="50%" alt="Die Umsatzliste mit Suche, Kontofilter, Kästchen zum Markieren und der Serie, zu der jede Buchung gehört" src="docs/screenshots/de/transactions-light.png">
  </picture>
</p>

Alle Buchungen durchsuchen und filtern; jede Zeile zeigt die Serie oder Umbuchung, zu der sie
gehört. Etwas Wiederkehrendes hat restgeld übersehen, etwa eine Telefonrechnung, die jeden Monat
anders ausfällt? Markiere die Buchungen und wähle **Wiederkehrend machen**: restgeld erkennt den
Rhythmus, du wählst den mittleren, letzten oder höchsten Betrag, und künftige Buchungen dieses
Empfängers kommen automatisch dazu.

### Konten: mit deiner Bank verbunden

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/de/accounts-dark.png">
    <img width="50%" alt="Konten: ein Girokonto, eine darüber abgerechnete Kreditkarte, die Ablagefläche für Bank-Exporte und die Verbindung zur Musterbank mit Jetzt abrufen, ihren Konten und der Freigabe" src="docs/screenshots/de/accounts-light.png">
  </picture>
</p>

Verbinde deine Bank einmal: Wähl sie aus der Liste (Suche nach Name oder Bankleitzahl), melde
dich mit Anmeldenamen und PIN deines Online-Bankings an, gib in deiner Banking-App oder per TAN
frei und wähl die Konten. Danach holt **Jetzt abrufen** die neuen Buchungen; der erste Abruf
nimmt alles, was die Bank aufbewahrt, je nach Bank drei Monate bis einige Jahre. Mit einer
passwortverschlüsselten Datenbank kann restgeld die PIN merken und beim Start abrufen.

Du kannst weiterhin den CAMT.052- oder CAMT.053-Export aus dem Online-Banking (eine ZIP oder
mehrere XML-Dateien; manche Banken nennen ihn nur „XML“) ins Fenster ziehen, etwa für ältere
Jahre. Überlappende Exporte und Abrufe werden entdoppelt. Umbuchungen zwischen deinen eigenen Konten und die monatliche
Kreditkartenabrechnung werden erkannt, damit nichts doppelt zählt.

### Sechs Farbschemata, Deutsch und Englisch

<p align="center">
  <img width="50%" alt="Die Übersicht in allen sechs Farbschemata" src="docs/screenshots/de/themes.png">
</p>

restgeld Hell und Dunkel sowie die vier Catppuccin-Varianten (Latte, Frappé, Macchiato, Mocha).
Beim ersten Start folgt restgeld der Hell-/Dunkel-Einstellung deines Desktops und deiner
Systemsprache.

## Schnell, und so fühlt es sich auch an

restgeld ist eine native App in Rust mit [GPUI](https://www.gpui.rs), dem GPU-beschleunigten
UI-Framework hinter dem Editor Zed. Keine Browser-Engine, keine Web-Ansicht.

- Erkennung und Vorhersage laufen nach jeder Entscheidung neu. In der Testsuite brauchen 10.000
  Buchungen mit 24 Monaten Vorhersage rund 25 ms; ein paar Jahre eines echten Kontos brauchen
  wenige Millisekunden.
- Die Umsatzliste baut nur die sichtbaren Zeilen: Scrollen durch 10.000 Buchungen kostet weniger
  als 1 ms pro Bild.
- Animationen, die auf einen Klick antworten, dauern 80 bis 200 ms und lassen dich nie warten;
  nur das Diagramm baut sich in 450 ms auf. Ist unter GNOME der Animationsschalter aus, schaltet
  restgeld sie ebenfalls ab.
- <kbd>Strg</kbd>+<kbd>1</kbd> bis <kbd>Strg</kbd>+<kbd>6</kbd> wechseln zwischen den Bereichen.

## Deine Daten bleiben auf deinem Rechner

restgeld hat keinen Server und kein Benutzerkonto. Deine Bankdaten liegen in einer einzigen
SQLite-Datei (unter Linux in `~/.local/share/restgeld/`, unter Windows in `%APPDATA%\restgeld\`).
Beim ersten Start entscheidest du: **mit Passwort verschlüsseln** (empfohlen; SQLCipher, AES-256)
oder unverschlüsselt speichern. Unter Einstellungen → Sicherheit lässt sich das später ändern.

Ein vergessenes Passwort lässt sich nicht wiederherstellen. Der Entsperr-Bildschirm bietet dann
an, alles zu löschen und neu anzufangen; danach rufst du deine Buchungen erneut ab oder
importierst sie.

Der Banksync spricht nur mit dem FinTS-Server deiner Bank, dessen Adresse aus dem offiziellen
Bankenverzeichnis in restgeld stammt, nur über HTTPS mit den eingebauten Root-Zertifikaten von
Mozilla und nur, während du verbindest oder abrufst. Er liest nur: restgeld kann keinen Auftrag
an die Bank senden. Deine PIN wird bei jedem Abruf abgefragt oder, wenn du willst, in der
verschlüsselten Datenbank gemerkt. Schlägt etwas fehl, gibt dir **Fehlerprotokoll kopieren** die
Schritte und die Rückmeldecodes der Bank für eine Fehlermeldung, ohne Namen, Kontonummern, Beträge
oder Zugangsdaten.

Mit `--data-dir <pfad>` oder `RESTGELD_DATA_DIR` liegen die Daten woanders. Die Einstellungen
liegen dann im selben Ordner, sodass ein Testordner deine echte Einrichtung nie berührt.

## Installation

### AppImage (jedes aktuelle Linux)

Lade `restgeld-<version>-x86_64.AppImage` aus dem [neuesten Release](../../releases/latest)
herunter, mach die Datei ausführbar und starte sie. Sie braucht einen Vulkan-Treiber; den bringt
jede gängige Distribution mit Mesa mit. Auf einem System ohne FUSE (manche Container) startest du
sie mit `--appimage-extract-and-run`.

### Windows 10 und 11

Lade `restgeld-<version>-x86_64-windows.zip` aus dem [neuesten Release](../../releases/latest)
herunter, entpacke sie und starte `restgeld.exe`; installieren musst du nichts. Die Datei ist nicht
signiert, deshalb meldet Windows beim ersten Start „Der Computer wurde durch Windows geschützt“:
klick auf „Weitere Informationen“ und dann auf „Trotzdem ausführen“. Die Windows-Version ist neu
und weniger erprobt als die für Linux.

### Nix / NixOS

Das Repository ist ein Nix-Flake. Sein Paket ist das offizielle Release für x86_64-Linux, dasselbe
Programm wie im AppImage, für NixOS lauffähig gemacht; kompiliert wird nichts. Ohne Installation
ausprobieren:

```sh
nix run github:Dakes/Restgeld
```

Unter NixOS installierst du es, indem du den Flake zu den Inputs deines System-Flakes und das Paket
zu deinen Paketen hinzufügst (`inputs` per `specialArgs` an deine Konfiguration übergeben):

```nix
# flake.nix
inputs.restgeld.url = "github:Dakes/Restgeld";

# configuration.nix
environment.systemPackages = [ inputs.restgeld.packages.${pkgs.stdenv.hostPlatform.system}.default ];
```

Mit Home Manager kommt dasselbe Paket in `home.packages`; ohne System-Flake installiert
`nix profile install github:Dakes/Restgeld` es für deinen Benutzer. Ein neues Release kommt mit
`nix flake update` in deinem System-Flake oder mit `nix profile upgrade --all`.

### Mit erfundenen Daten ausprobieren

```sh
restgeld --demo
```

startet mit einem erfundenen Haushalt (14 Monate Buchungen auf zwei Konten, drei geplante
Einträge) und einer erfundenen Bank, „Musterbank eG“, an der du Verbinden, jede Art der Freigabe
und Abrufen ausprobieren kannst, in einem temporären Ordner. Deine eigenen Daten bleiben
unberührt. Alle Screenshots oben zeigen diese Demo.

## Banken

**Banksync** funktioniert mit Banken in Deutschland, die FinTS mit PIN und TAN anbieten, also mit
den meisten Banken und Sparkassen. Du brauchst den Anmeldenamen deines Online-Bankings, deine PIN
und die Freigabe, die du ohnehin nutzt (Banking-App oder TAN). Jede Bank muss die
FinTS-Registrierung von restgeld erst übernehmen, und Banken tun das zu unterschiedlichen Zeiten:
Bis dahin antwortet eine Bank, dass sie restgeld noch nicht kennt. Export-Dateien funktionieren in
der Zeit trotzdem.

restgeld ruft ein Konto als CAMT ab, wenn die Bank es anbietet, sonst als MT940. Ein Konto, das
als MT940 abgerufen wird, nimmt keine Export-Dateien an, und ein Konto mit Buchungen aus
Export-Dateien wird nicht als MT940 abgerufen: Beide Formate beschreiben dieselbe Buchung
verschieden, sie stünde sonst doppelt da. CAMT-Konten nehmen beides.

Was bisher getestet ist:

| | Mit einer echten Bank | Ohne Bank (simulierte Bank, Testdaten) |
|---|---|---|
| Anmelden und Abruf als CAMT | GLS Bank | ja |
| Abruf als MT940 | nein (die GLS bietet CAMT) | ja |
| Freigabe in der Banking-App | GLS Bank | ja |
| Eingetippte TAN | nein | ja |
| photoTAN- oder QR-Bild | nein | ja |
| chipTAN-Flickercode | nein | ja |

Alles andere, vor allem jede andere Bank, ist ungetestet. Klappt es mit deiner Bank nicht, eröffne
bitte ein Issue und häng das kopierte Fehlerprotokoll an; es enthält keine persönlichen Daten.

**Export-Dateien:** restgeld liest die ISO-20022-Formate CAMT.052 und CAMT.053, die das
Online-Banking deutscher Banken als Export anbietet; manche Banken nennen das nur „XML“. Getestet
sind sie bisher mit Exporten der GLS Bank und von Vivid Business. CAMT ist ein Standard, daher
sollten Exporte anderer Banken ebenso funktionieren. Exporte als MT940, CSV oder PDF liest
restgeld nicht. Eine Datei, die restgeld nicht lesen kann, bekommt eine Zeile mit dem Grund, und
ein Link unter dem Importergebnis öffnet ein GitHub-Issue mit einem kurzen Bericht: nur die Art
jedes Fehlers, keine Dateinamen, Konten oder Beträge. Häng bitte nie einen echten Kontoauszug an.

restgeld funktioniert mit jeder Währung: Du wählst deine beim ersten Start und kannst sie in den
Einstellungen ändern. Beträge erscheinen mit ihrem Symbol und ihren Nachkommastellen und werden
nie umgerechnet; eine Datei in einer anderen Währung wird nicht importiert. Tausender trennt ein
Leerzeichen (`1 234,50 €`), deshalb trennen beim Eintippen „.“ und „,“ in beiden Sprachen die
Nachkommastellen ab: `1234,50` und `1234.50` sind derselbe Betrag.

## Selbst bauen

Mit Nix und Flakes:

```sh
nix develop -c cargo run --release -p restgeld
nix develop -c cargo test --workspace
```

Ohne Nix brauchst du [rustup](https://rustup.rs) (es installiert die Rust-Version aus
`rust-toolchain.toml`), einen C-Compiler und die Build-Abhängigkeiten von GPUI; unter Debian oder
Ubuntu:

```sh
sudo apt-get install build-essential pkg-config cmake clang \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev \
  libfontconfig-dev libfreetype-dev libx11-dev libx11-xcb-dev libxcb1-dev libxcursor-dev \
  libxi-dev libxrandr-dev libssl-dev libzstd-dev libasound2-dev perl
cargo run --release -p restgeld
```

Unter Windows brauchst du rustup, die Visual Studio Build Tools („Desktopentwicklung mit C++“) und
[Strawberry Perl](https://strawberryperl.com) für das mitgelieferte OpenSSL (das Perl von Git
funktioniert nicht); dann in der PowerShell `cargo run --release -p restgeld`.

Ein selbst gebautes restgeld hat keine FinTS-Produktregistrierung, die haben nur die offiziellen
Releases: Es sagt das auf dem Konten-Bildschirm und kann nicht von Banken abrufen, Export-Dateien
funktionieren wie gewohnt. Mit einer eigenen Registrierung der Deutschen Kreditwirtschaft setzt du
sie beim Bauen: `RESTGELD_FINTS_PRODUCT_ID=<deine Nummer> cargo build --release -p restgeld`.

Aufbau: `crates/restgeld-core` (Fachlogik, kein IO), `crates/restgeld-camt` (Kontoauszugsdateien),
`crates/restgeld-fints` (Banksync), `crates/restgeld-store` (SQLite), `crates/restgeld` (die App). Geplant wird mit
[OpenSpec](https://github.com/Fission-AI/OpenSpec) in `openspec/`; Code, Kommentare und
Planungsdokumente sind auf Englisch. Änderungen stehen in [CHANGELOG.md](CHANGELOG.md).

## Lizenz

GPL-3.0-or-later, siehe [LICENSE](LICENSE). Material von Dritten (Catppuccin-Paletten, die
Schrift Instrument Sans, GPUI) ist in [NOTICES.md](NOTICES.md) aufgeführt.
