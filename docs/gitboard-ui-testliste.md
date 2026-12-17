# Gitboard · Testliste für das UI-Update

Starte den neuen Windows-Build in `desktop/target/release/gitboard.exe`. Zum Prüfen der Bewegungen müssen die Windows-Animationen eingeschaltet sein. Nutze für Agenten, CI und Merge ein Test-Repository. Der Modellvergleich verbraucht zwei Modellaufrufe und kann weitere Tool-Aufrufe auslösen.

## Chat · Eingabe und Pip

- [ ] Neuen Chat öffnen. Pip steht über „What are we building?“. „Explore“ und „Review“ öffnen einen Ask-Entwurf, „Build“ einen Agent-Entwurf.
- [ ] Eingabe fokussieren, schreiben, mehrere Zeilen einfügen und leeren. Das Feld wächst beim Schreiben und wird beim Leeren wieder kompakt.
- [ ] Über „+“ nacheinander eine Datei, ein Bild, einen PR, ein Issue und eine Kontextquelle auswählen. Chips einzeln entfernen.
- [ ] Mit @ direkt nach einer Quelle suchen. Bestehender Text bleibt erhalten.
- [ ] Ask, Plan und Agent wechseln. Im Agent-Menü die Bestätigung für „Full access“ öffnen und abbrechen.
- [ ] Repo wechseln. Im Modellmenü Modell und Reasoning Effort ändern und die Auswahl erneut prüfen.
- [ ] Einen mindestens drei Zeichen langen Dateinamen ohne Endung aus dem verbundenen Repo schreiben. Vorschlag anklicken und den neuen Chip prüfen.
- [ ] Pip beim Tippen und beim Hinzufügen einer Quelle beobachten. Die Blickrichtung wechselt.
- [ ] Akzentfarbe wechseln. Pip, Sendetaste und aktive Anzeigen übernehmen die Farbe.

## Chat · Laufende Antwort

- [ ] Eine längere Aufgabe senden. Die Nachricht gleitet nach oben, Pip erscheint am ersten Agentenschritt und unten rechts schimmert eine silberne Taste mit schwarzem Quadrat. Oben rechts gibt es keine zweite Taste.
- [ ] Während der Arbeit eine Rückfrage tippen. Die silberne Taste wechselt zum farbigen Sendepfeil. Die Eingabe schnell löschen und erneut tippen. Die Animation kehrt flüssig um.
- [ ] Eine Rückfrage abschicken. Die Taste wird wieder silbern und der Agent arbeitet weiter. Bei fehlender Unterstützung für direkte Rückfragen oder geändertem Modell landet sie in der Warteschlange.
- [ ] „Queue“ gezielt wählen und die Reihenfolge der Nachrichten prüfen.
- [ ] Während eines Codeblocks bei leerem Eingabefeld unten rechts auf das schwarze Quadrat klicken. Der Text und die laufenden Schritte bleiben sichtbar, die Taste zeigt das farbige Dreieck zum Fortsetzen.
- [ ] Den Tab wechseln, zurückkehren und fortsetzen. Die neue Ausgabe schließt an die bisherige Antwort an.
- [ ] Während einer Pause mit Umschalt-Klick abbrechen. Die bisherige Ausgabe bleibt mit „Interrupted“ im Verlauf. Am Tab erscheint keine rote Leiste.
- [ ] Eine weitere Antwort pausieren und die App neu starten. Der Zwischenstand bleibt einmal im Verlauf. Der Prozess selbst wird nicht neu gestartet.
- [ ] Text und einen längeren Codeblock anfordern. Wörter, Cursor, Brille und neue Codezeilen beobachten.
- [ ] Bei langer Antwort nach oben scrollen. Die Leseposition bleibt stehen. Über den Pfeil zurück ans Ende springen.
- [ ] In einem langen Chat mit mindestens vier Fragen die Markierungen rechts prüfen. Darüberfahren zeigt den Text, Klicken springt zur Frage.
- [ ] Agenten eine Datei suchen, ändern und Tests ausführen lassen. Aktuelle Aktion, abgeschlossene Schritte und Fehler in der Timeline prüfen. Details auf- und zuklappen.
- [ ] Bei Codex auf die letzten Ausgabezeilen achten, sofern das CLI laufende Terminalausgaben liefert.
- [ ] Auf den dezenten Schimmer am Eingaberahmen, die Freigabeaufforderung und den Abschlussimpuls achten. Am unteren Rand der Eingabe läuft kein Balken.
- [ ] Bei aktivierter Spracheingabe den Pegel prüfen.
- [ ] Bei deaktivierten Windows-Animationen den Ablauf erneut prüfen.

## Chat · Ergebnisse und Interaktionen

- [ ] Im Test-Repo nach einer Änderung die Live-Vorschau mit dem tatsächlichen Diff vergleichen.
- [ ] Native Gitboard-Komponenten für einen Dateibaum, Diff, Testlauf und Terminal anfordern. Verzeichnisse, Fehlerdetails und Ausgaben ein- und ausklappen.
- [ ] Entscheidungskarten mit einer Empfehlung anfordern. „Choose“ schreibt die Antwort als Entwurf.
- [ ] Tabelle und Liniendiagramm anfordern. Zeilen erscheinen versetzt, das Diagramm baut sich auf.
- [ ] Code kopieren und den Bestätigungshaken prüfen. Den Block an seiner Kopfzeile in die Eingabe ziehen.
- [ ] Über eine eigene und eine Agenten-Nachricht fahren. Die Büroklammer in die Eingabe ziehen.
- [ ] Antworttext markieren und „Ask about selection“ wählen. Zitat ergänzen und abschicken.
- [ ] Über das Branch-Symbol einen neuen Chat beginnen. Kontext bis zur gewählten Nachricht prüfen.
- [ ] Über den Stift eine frühere Frage bearbeiten und erneut senden. Der ursprüngliche Verlauf bleibt erhalten.

## Profil und Git-Statistiken

- [ ] Auf den Avatar unten links klicken. Das Profil öffnet sich als eigene Seite. Die Anzahl offener Tabs bleibt gleich.
- [ ] Der Avatar bleibt ohne farbige Hintergrundfläche. Links ist der schmale Aktivitätsindikator sichtbar.
- [ ] „Weekdays“ und „Weekly trend“ einmal vollständig laden lassen, Gitboard neu starten und direkt zum Profil wechseln. Gespeicherte Werte sind beim Umschalten sichtbar, während Gitboard ältere Daten im Hintergrund aktualisiert.
- [ ] Eigene Repositories und die Gruppen der einzelnen Organisationen unabhängig voneinander ein- und ausklappen. Repositories anderer Benutzer stehen unter „Shared with me“.
- [ ] Avatar, Anzeigename und GitHub-Login oben links prüfen. „Sign out“ steht rechts und warnt bei offenen Review-Entwürfen.
- [ ] Nur der unterstrichene @Nutzername öffnet beim Klick das GitHub-Profil. Avatar, Anzeigename und freie Fläche bleiben ohne Aktion.
- [ ] Über Strg+K und „Profile“ dieselbe Seite öffnen.
- [ ] In der Heatmap mehrere Tage prüfen. Die Farbe steht für alle Beiträge. Der Tooltip zeigt separat die Commit-Zahl.
- [ ] Die aktiven Tage, die aktuelle Serie und die längste Serie mit dem Jahreskalender vergleichen.
- [ ] „Weekdays“ öffnen. Die sieben Balken zeigen die Commits der letzten zwölf Wochen nach Wochentag.
- [ ] „Weekly trend“ öffnen. Die zwölf Punkte ergeben zusammen denselben Commit-Gesamtwert wie die Wochentage.
- [ ] „Months“ zeigt die Beiträge für zwölf Kalendermonate einschließlich des laufenden Monats.
- [ ] Über Balken und Punkte fahren. Zeitraum, Wert und prozentualen Anteil prüfen.
- [ ] Die Primary Color ändern. Die Diagramme übernehmen die neue Farbe.
- [ ] In einem schmalen Fenster die Heatmap horizontal scrollen.
- [ ] Unter „Repositories“ Sortierung nach letztem Push, Sprache, Sterne und Status prüfen. Ein Klick öffnet das Repo.
- [ ] Bei mehr als 30 Repositories „Load more“ anklicken. Die Liste wächst ohne doppelte Einträge.
- [ ] Im Profil R drücken. Die Daten werden aktualisiert.

## 1 · Pip

- [ ] Gitboard starten. Pip oben links öffnet die Augen und blinzelt zweimal.
- [ ] Über Pip streichen. Seine Augen folgen der Maus.
- [ ] Einmal klicken. Pip macht einen Salto.
- [ ] Fünfmal schnell klicken, jeweils innerhalb von 600 ms. Der fünfte Salto geht rückwärts.
- [ ] Fünf Minuten nichts eingeben. Pip schläft oben links ein.
- [ ] Die Maus bewegen. Pip wacht auf.
- [ ] Einen Agenten im Hintergrund arbeiten lassen. Pip schaut gelegentlich zu den Tabs.
- [ ] Eine Freigabe offen lassen. Pip schaut erwartungsvoll nach oben.
- [ ] Einen Agenten pausieren. Pip im Chat schließt die Augen.
- [ ] Eine Datei mit dem Lesewerkzeug öffnen lassen. Pip trägt eine Brille.
- [ ] Websuche oder Git Fetch ausführen lassen. Pip zeigt die Lupe.
- [ ] Tests starten lassen, etwa mit `cargo test`. Pip schaut konzentriert.
- [ ] Einen fehlschlagenden Befehl ausführen lassen. Pip erschrickt kurz.
- [ ] Nach einem Fehler einen erfolgreichen Befehl ausführen lassen. Pip zwinkert.
- [ ] Einen Lauf mit ausschließlich erfolgreichen erkannten Tests abschließen. Pip hüpft mit Sternen.
- [ ] Eine Kontextkomprimierung beobachten. Pip wird kurz zusammengedrückt, sofern der Anbieter das Ereignis meldet.
- [ ] Unter Windows diktieren. Der Mund bewegt sich mit der Lautstärke.
- [ ] Einen Lauf über zwei Minuten arbeiten lassen. Die Tasse erscheint für sechs Sekunden und danach alle 30 Sekunden erneut.
- [ ] Primary Color wechseln. Die neue Farbe wandert durch Pips Fell.

## 2 · Dashboard

- [ ] Aktualisieren anklicken. Bei längeren Anfragen verwandelt sich der Pfeil in fünf Balken. Die Welle läuft von links nach rechts und wird am Ende wieder zum Pfeil.
- [ ] Während der Rückbewegung erneut aktualisieren. Die Form geht ohne Sprung in den nächsten Zustand über.
- [ ] Dieselbe Animation beim Aktualisieren in Docker und in der Nutzungsübersicht prüfen.
- [ ] „Workflow runs“ aktualisieren. Der graue Pfeil geht in fünf graue Balken über. Auch in „Running“ erscheint die graue Welle.
- [ ] Bei reduzierter Bewegung bleiben die Balken während des Ladens statisch.

- [ ] Ein sichtbares Issue oder einen PR extern aktualisieren und die Synchronisierung abwarten. Der geänderte Eintrag leuchtet kurz in der Akzentfarbe.
- [ ] Ohne Änderung erneut aktualisieren. Unveränderte Zeilen bleiben ruhig.

## 3 · Chat und Kontext

Ziehe die Quellen auf die Eingabe, einen offenen Chat-Tab oder das Chat-Symbol links. Für den direkten Weg zur Eingabe eignen sich zwei nebeneinander geöffnete Ansichten. Prüfe vor dem Senden den Chip.

- [ ] Issue-Titel aus dem Dashboard ziehen.
- [ ] PR-Titel aus dem Dashboard ziehen.
- [ ] Einen anderen Chat aus der Verlaufsliste ziehen.
- [ ] Eine Notiz aus der Liste ziehen.
- [ ] Eine Datei aus dem Explorer direkt auf die Eingabe ziehen.
- [ ] Einen fehlgeschlagenen Workflow aus Actions ziehen.
- [ ] Einen Log-Ausschnitt über „Open in chat“ ziehen.
- [ ] Einen Commit aus der Commit-Liste ziehen.
- [ ] Docker-Protokolle über „Live logs“ ziehen.
- [ ] Einen Chat- oder Notiz-Tab auf die Eingabe ziehen.
- [ ] Anhang mit dem Kreuz entfernen. Andere Anhänge bleiben erhalten.
- [ ] Beim Annähern mit einer Datei auf die magnetische Bewegung und den farbigen Rahmen achten.

### Smart Paste und Auswahl

- [ ] Einen einzelnen GitHub-Issue-Link mit Strg+V einfügen. Es erscheint ein Kontext-Chip.
- [ ] Mit einem PR-Link wiederholen.
- [ ] Mit einem Commit-Link wiederholen.
- [ ] Mit einem Link zu einem Actions-Lauf wiederholen.
- [ ] Rust-Code wie `fn main() {}` einfügen. Der Code erhält einen Markdown-Block mit Sprachangabe.
- [ ] JSON oder Python einfügen. Die Sprache wird bei typischem Aufbau erkannt.
- [ ] Normalen Text und bereits eingerahmten Code einfügen. Der Inhalt bleibt unverändert.
- [ ] Text in einer gerenderten Antwort markieren und rechtsklicken. Ein Ask-Entwurf mit der Auswahl öffnet sich.
- [ ] Text in einer Notiz markieren und Strg+Umschalt+E drücken. Der Entwurf lässt sich vor dem Senden bearbeiten.

### Während der Arbeit

- [ ] Einen Agenten mit mehreren Schritten starten. Die aktuellen Aktionen erscheinen kompakt und abgeschlossene Schritte bekommen Haken.
- [ ] Den Aktivitätstitel anklicken. Die Details lassen sich einsehen.
- [ ] Einen Plan abarbeiten lassen. Haken und Fortschritt folgen den gemeldeten Schritten.
- [ ] Auf den Abschluss warten. Ohne eingeschobene Nachrichten schrumpft der Verlauf auf eine Zeile mit Änderungszahlen.
- [ ] Während einer Dateiänderung auf Dateiname und +/− über der Eingabe achten. „View changes“ öffnet den Diff der Datei. Ohne eindeutige Pfadangabe dient eine geänderte Datei als Vorschau.
- [ ] Während des Laufs drei Folgeaufträge über „Queue“ einreihen.
- [ ] Einen Auftrag per Drag & Drop verschieben. Die Nachbarn weichen aus.
- [ ] „First“ anklicken. Der Auftrag steht an erster Stelle.
- [ ] Mit leerer Eingabe „Edit“ anklicken. Text ändern und wieder über „Queue“ einreihen.
- [ ] „Merge next“ bei zwei Aufträgen mit gleichem Modell und Aufwand anklicken. Beide Texte stehen in einem Auftrag.
- [ ] Nach Abschluss die Reihenfolge der Folgeaufträge prüfen.

- [ ] Über eine fertige Antwort fahren. Unter der Antwort bleiben die Aktionsleiste und die Vorschläge ausgeblendet.

### Zwei Modelle vergleichen

- [ ] In einem neuen Agent-Chat ein lokales Repo und Modell A auswählen. Im Modellmenü neben Modell B „Compare“ wählen.
- [ ] Die Ankündigung beider Läufe prüfen. Mit dem Kreuz lässt sich der Vergleich abbrechen.
- [ ] Erneut wählen und eine kleine Aufgabe senden. Zwei Chats und getrennte Worktrees entstehen.
- [ ] Über „Open“ beide Ergebnisse ansehen. Dauer, Dateien, +/− und erfolgreiche Testbefehle vergleichen. „Tests unknown“ bedeutet fehlende Testdaten.
- [ ] „Use this“ wählen. Die bevorzugte Variante öffnet sich zur Prüfung. Beide Worktrees bleiben erhalten.

## 4 · Tabs

- [ ] Rechtsklick auf die Tab-Leiste. „Close all tabs“ ist im hellen und dunklen Theme auch beim Hover gut lesbar.

- [ ] Einen Agenten ohne Plan starten. Ein Lichtpunkt wandert in der Primary Color.
- [ ] Einen Plan mit abgeschlossenen Schritten ansehen. Die Linie zeigt den Anteil erledigter Schritte.
- [ ] Eine Rückfrage offen lassen. Die Linie wird gelb.
- [ ] Einen Lauf mit Fehler beenden. Die Linie wird rot.
- [ ] Einen Lauf erfolgreich beenden. Die Linie wird kurz grün.
- [ ] Rund 400 ms über einem Chat-Tab bleiben. Die Vorschau zeigt Aktivität, Dateianzahl und einen Nachrichtenausschnitt.
- [ ] Über einem geladenen PR-Tab bleiben. Checks, Review und Merge-Status erscheinen, fehlende Werte als Strich.

## 6 · Merge

- [ ] Einen dafür vorgesehenen Test-PR erfolgreich mergen. Zwei violette Linien treffen sich in einem Punkt, anschließend erscheint ein Haken.

## 7 und 8 · Kleine UI-Details

- [ ] Aktualisieren oder Senden drücken. Der Button federt leicht zurück.
- [ ] Über ein Sidebar-Icon fahren. Es hebt sich leicht.
- [ ] Zwischen Sidebar-Seiten wechseln. Der aktive Indikator gleitet mit.
- [ ] Eine Chat-Checkliste abhaken. Der Haken wird eingeblendet.
- [ ] Ein Dropdown öffnen. Das Menü bewegt sich kurz in Position.
- [ ] Auf einen Tooltip warten. Er blendet sich mit einer kleinen Bewegung ein.
- [ ] Ein Eingabefeld fokussieren. Der Rahmen baut sich weich auf.
- [ ] Zwei Kontextquellen nacheinander hinzufügen. Jeder neue Chip erscheint einzeln.
- [ ] Eine Testnotiz über die Liste löschen. Die Zeile schrumpft und verschwindet.
- [ ] Einen Agentenplan fortsetzen. Der Fortschrittsbalken geht weich zum neuen Wert über.
- [ ] Den Issue-Zähler durch eine Änderung aktualisieren. Die geänderten Ziffern rollen.
- [ ] Eine Notiz ändern und die automatische Speicherung abwarten. „Saved“ mit Haken erscheint kurz.
- [ ] Leere Chat-Eingabe absenden. Sie wackelt leicht.
- [ ] Zwischen Hell und Dunkel wechseln. Die Oberflächenfarben gehen ineinander über.
- [ ] Ein neu geladenes Bild ansehen. Die unscharfe Vorschau wird scharf.
- [ ] Eine neue Benachrichtigung empfangen. Das Badge an der Glocke federt ein.
- [ ] Eine neue Akzentfarbe wählen. Am Farbkreis startet eine Welle und die UI-Akzente wechseln mit.

### Töne in den Benachrichtigungseinstellungen

- [ ] „Chat response complete“ einschalten und eine Antwort abschließen lassen.
- [ ] „Build passed“ einschalten und einen bereits sichtbaren laufenden Build erfolgreich beenden lassen.
- [ ] „Merge completed“ beim nächsten Test-Merge prüfen.
- [ ] „Agent needs a decision“ mit einer Freigabe testen.
- [ ] Jeden Ton einzeln ausschalten und Gitboard neu starten. Die Auswahl bleibt gespeichert.

## 10 · While you were away

Gitboard einmal angemeldet öffnen und die Synchronisierung abwarten. Anschließend mindestens fünf Minuten in einer anderen Anwendung arbeiten. Währenddessen müssen neue Ereignisse eintreten.

- [ ] Zum Dashboard zurückkehren. Die Karte erscheint bei erfassten Änderungen.
- [ ] Erfolgreiche und fehlgeschlagene Builds prüfen. Fehlgeschlagene Workflows mit „deploy“ im Namen werden gesondert angezeigt.
- [ ] Neue PR-Kommentare anhand der GitHub-Benachrichtigungen prüfen. Gitboard zählt betroffene Threads.
- [ ] Einen Agenten im Hintergrund fertig werden lassen und den Eintrag öffnen.
- [ ] Eine offene Agentenentscheidung über „Needs input“ anspringen.
- [ ] „Show changes“ wählen. Die einzelnen Ziele lassen sich direkt öffnen.
- [ ] „Summary“ wählen. Die gruppierten Zähler erscheinen wieder.
- [ ] „Dismiss“ wählen. Die Karte verschwindet.
- [ ] Ohne neue Ereignisse zurückkehren. Es erscheint keine leere Karte.
