# IT-Organizer Pro für Windows x64

IT-Organizer Pro ist eine native Desktop-Anwendung zur Verwaltung von Servern, Zugängen, Schlüsseln und Wartungsterminen. Die Rust-Oberfläche startet ein lokales .NET-Backend. Zum Einrichten eines verschlüsselten Arbeitsbereichs eine Master-Passphrase wählen. SSH- oder VNC-Verbindungen werden für den ausgewählten Server aufgebaut. Die manuelle Updateprüfung unter **Einstellungen → App-Info** verwendet den stabilen KICO-Kanal.

## Starten

Das Windows-ZIP vollständig in einen Ordner entpacken und `IT-Organizer-Pro.exe` aus dem Unterordner `IT-Organizer-Pro` starten. Das Backend und die drei Hilfsprogramme gehören in denselben Ordner. [Produktseite auf stickelbroeck.com](https://stickelbroeck.com/#it-organizer-pro)

Zur Deinstallation die App schließen und den entpackten Programmordner löschen. Der Arbeitsbereich bleibt erhalten. Er liegt standardmäßig unter `%LOCALAPPDATA%\StickelbroeckLabs\ITOrganizerProNative`.

## Bauen und prüfen

Der Workflow in [.github/workflows/windows.yml](.github/workflows/windows.yml) dokumentiert die Schritte auf Windows x64. Er verwendet Rust 1.98.1 mit MSVC, das Windows SDK mit Ressourcencompiler, das .NET SDK 10.0.402 und Python ab 3.11. Für die Python-Integrationstests stehen die Abhängigkeiten in `native/tests/requirements.txt`.

1. Backend, Frontend und Migrationstools mit den im Workflow aufgeführten Befehlen testen.
2. Das Backend als eigenständige Windows-Anwendung veröffentlichen. Die Rust-Programme für `x86_64-pc-windows-msvc` mit statischer C-Laufzeit bauen.
3. Im Repository-Stamm `python native/scripts/package-ci.py windows-x64` aufrufen. Bei einem Quellarchiv ohne Git-Metadaten zusätzlich `--code-commit` mit der Herkunftskennung des Quellstandes angeben.
4. Zum Prüfen des Pakets `python native/tests/release_smoke.py --platform windows-x64 native/migration/native-legacy-test.age` ausführen. Die verschlüsselte Testdatei erzeugt der Migrationstest im Workflow aus synthetischen Beispieldaten.

Das ZIP liegt unter `native/output/windows-x64.zip`. Die Lizenzhinweise der eingebundenen Schriften und Bibliotheken liegen im Paket unter `windows-x64/licenses/`.

## Code signing policy

Martin Stickelbroeck entwickelt den Windows-Client, prüft externe Codebeiträge und gibt jedes signierte Release frei. Die fünf Programme im Windows-Direktdownload tragen seine Authenticode-Signatur mit einem selbst ausgestellten Zertifikat und einem RFC-3161-Zeitstempel. Windows vertraut diesem Zertifikat standardmäßig nicht. Beim ersten Start kann SmartScreen eine Warnung anzeigen. [GitHub-Profil @ST1CKEL](https://github.com/ST1CKEL) · [Microsoft zu SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)

**Windows x64, Version 1.1.2** · [Signiertes ZIP im stabilen Kanal](https://download.kico-dev.de/it-organizer-pro/1.1.2/IT-Organizer-Pro-1.1.2-windows-x86_64.zip) · [Update-Assistent für eine vorhandene 1.1.1](https://download.kico-dev.de/it-organizer-pro/1.1.2/IT-Organizer-Update-1.1.2.exe) · [Prüfsummen für ZIP und Assistent](https://download.kico-dev.de/it-organizer-pro/1.1.2/SHA256SUMS) · [KICO-Versionsdaten mit SHA-256](https://update.kico-dev.de/v1/apps/it-organizer-pro/latest?os=windows&arch=x86_64&channel=stable)

**Früherer Direktdownload, Version 1.1.0** · [Signiertes ZIP](https://download.kico-dev.de/it-organizer-pro/1.1.0/IT-Organizer-Pro-1.1.0-windows-x86_64-authenticode.zip) · [Öffentliches Zertifikat](native/distribution/Martin-Stickelbroeck-9975d603f4b1.cer) · [Prüfsummen](https://download.kico-dev.de/it-organizer-pro/1.1.0/IT-Organizer-Pro-1.1.0-windows-x86_64-authenticode.SHA256SUMS)

| SHA-256 | Erwarteter Wert |
|---|---|
| Signierter ZIP-Direktdownload 1.1.0 | `bc540e405b8c2366efe615a5a6f4db1867215fd8ae98cfe0272e7db8d356b699` |
| Herausgeberzertifikat (DER) | `9975d603f4b1dd1acea832c643bbf4b5f5dc9e8db695f10cdc49bd181b6cc611` |

Mit `Get-FileHash -Algorithm SHA256` lässt sich die heruntergeladene Datei mit dem veröffentlichten Wert vergleichen. Ab Version 1.1.2 unter **Einstellungen → App-Info** nach Updates suchen, offene Änderungen speichern und **Update installieren und neu starten** wählen. Die App prüft die Paketgröße, den SHA-256-Wert und die KICO-Archivsignatur. Anschließend ersetzt der Updater die Programmdateien und startet die App mit demselben Arbeitsbereich neu. Der Programmordner muss für den angemeldeten Benutzer beschreibbar sein.

Für den einmaligen Wechsel von 1.1.1 auf 1.1.2 die vorhandene App öffnen, offene Änderungen speichern, den oben verlinkten Update-Assistenten starten und den angezeigten Programmpfad bestätigen. Der Assistent verwendet das gleiche signierte ZIP aus dem stabilen Kanal. Das selbst ausgestellte Herausgeberzertifikat kann eine Windows-Warnung auslösen.

Für ein Release prüft der Herausgeber den Ausgangsbuild und signiert die fünf EXE-Dateien lokal. Das Signierskript prüft den Programmcode gegen den Originalbuild, den Zertifikatfingerabdruck und die Zeitstempel, bevor es das fertige Archiv schreibt. [Signierskript](native/scripts/sign-windows-release.py) · [Windows-Build](.github/workflows/windows-release-candidate.yml)

### Datenschutz und Netzwerkverbindungen

- Ein Klick auf **Nach Updates suchen** sendet die Produktkennung, die installierte Version, das Betriebssystem, die Prozessorarchitektur und den Updatekanal an `update.kico-dev.de`. Wer anschließend den Download auswählt, ruft das Paket von `download.kico-dev.de` ab. Beim jeweiligen HTTPS-Abruf ist die IP-Adresse der anfragenden Verbindung für den Dienst sichtbar.
- SSH- und VNC-Sitzungen sowie freigegebene SSH-Diagnosen verbinden sich mit dem konfigurierten Zielserver. Bei einem eingerichteten SSH-Tunnel läuft die VNC-Verbindung über den gewählten SSH-Server.
- Bei einem online geöffneten Team-Arbeitsbereich gleicht die App Änderungen im Hintergrund mit dem eingerichteten Teamdienst ab. Der Arbeitsbereichsinhalt wird verschlüsselt übertragen. Der Dienst verarbeitet außerdem den Teamnamen, die Namen und Rollen der Mitglieder, öffentliche Empfängerschlüssel und Angaben zu Einladungen.

## Lizenz

Der Quellcode des nativen Windows-Clients steht unter der MIT-Lizenz. Rechteinhaber ist Martin Stickelbroeck. Das eingebettete Stickelbroeck-Labs-Logo darf mit den Quellen weitergegeben werden. Für mitgelieferte Schriften und Bibliotheken gelten ihre jeweiligen Lizenzen. [MIT-Lizenz](LICENSE) · [Lizenzhinweise zu den Schriften](assets/fonts/)
