# IT-Organizer Pro für Windows x64

IT-Organizer Pro ist eine native Desktop-Anwendung zur Verwaltung von Servern, Zugängen, Schlüsseln und Wartungsterminen. Die Rust-Oberfläche startet ein lokales .NET-Backend. Zum Einrichten eines verschlüsselten Arbeitsbereichs eine Master-Passphrase wählen. SSH- oder VNC-Verbindungen werden für den ausgewählten Server aufgebaut. Die manuelle Updateprüfung unter **Einstellungen → App-Info** verwendet den stabilen KICO-Kanal.

## Starten

Das Windows-ZIP vollständig in einen Ordner entpacken und `IT-Organizer-Pro.exe` aus dem Unterordner `IT-Organizer-Pro` starten. Das Backend und die drei Hilfsprogramme gehören in denselben Ordner. [Öffentliche Produktseite](https://kico-dev.de/#it-organizer-pro)

Zur Deinstallation die App schließen und den entpackten Programmordner löschen. Der Arbeitsbereich bleibt erhalten. Er liegt standardmäßig unter `%LOCALAPPDATA%\StickelbroeckLabs\ITOrganizerProNative`.

## Bauen und prüfen

Der Workflow in [.github/workflows/windows.yml](.github/workflows/windows.yml) dokumentiert die Schritte auf Windows x64. Er verwendet Rust 1.98.1 mit MSVC, das Windows SDK mit Ressourcencompiler, das .NET SDK 10.0.402 und Python ab 3.11. Für die Python-Integrationstests stehen die Abhängigkeiten in `native/tests/requirements.txt`.

1. Backend, Frontend und Migrationstools mit den im Workflow aufgeführten Befehlen testen.
2. Das Backend als eigenständige Windows-Anwendung veröffentlichen. Die Rust-Programme für `x86_64-pc-windows-msvc` mit statischer C-Laufzeit bauen.
3. Im Repository-Stamm `python native/scripts/package-ci.py windows-x64` aufrufen. Bei einem Quellarchiv ohne Git-Metadaten zusätzlich `--code-commit` mit der Herkunftskennung des Quellstandes angeben.
4. Zum Prüfen des Pakets `python native/tests/release_smoke.py --platform windows-x64 native/migration/native-legacy-test.age` ausführen. Die verschlüsselte Testdatei erzeugt der Migrationstest im Workflow aus synthetischen Beispieldaten.

Das ZIP liegt unter `native/output/windows-x64.zip`. Die Lizenzhinweise der eingebundenen Schriften und Bibliotheken liegen im Paket unter `windows-x64/licenses/`.

## Code signing policy

Version 1.1.0 auf kico-dev.de wird mit einer Signatur für die integrierte Updateprüfung ausgeliefert. Die öffentliche Authenticode-Signatur für Windows steht aus.

Nach der Aufnahme in das Signierprogramm kann ein berechtigter Maintainer den Workflow [Windows OSS signing](.github/workflows/signpath-windows.yml) mit `sign_windows` starten. Er baut den gewählten Git-Stand, reicht dessen CI-Artefakt bei SignPath ein und wartet auf die manuelle Freigabe. Die [Artefaktkonfiguration](native/distribution/signpath-windows.xml) bezeichnet genau die fünf Windows-Programme. Als Ergebnis liefert der Workflow ein separates, geprüftes ZIP.

Für die Integration werden die von SignPath zugewiesenen Werte `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG` und `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` als GitHub-Actions-Variablen hinterlegt. `SIGNPATH_API_TOKEN` wird als GitHub-Actions-Secret eingerichtet.

## Lizenz

Der Quellcode des nativen Windows-Clients steht unter der MIT-Lizenz. Rechteinhaber ist Martin Stickelbroeck. Das eingebettete Stickelbroeck-Labs-Logo darf mit den Quellen weitergegeben werden. Für mitgelieferte Schriften und Bibliotheken gelten ihre jeweiligen Lizenzen. [MIT-Lizenz](LICENSE) · [Lizenzhinweise zu den Schriften](assets/fonts/)
