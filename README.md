# gitboard

Ein schlankes Dashboard für deine Arbeit auf GitHub: zugewiesene Issues und Pull Requests, Review-Anfragen und Pipelines auf einen Blick, mit Live-Status statt ständigem Neuladen.

## Funktionen

**Todos** (`/github`)
- Zugewiesene Issues und PRs, nach Repository gruppiert; PRs erscheinen unter dem Issue, das sie schließen
- Eigener Bereich „Review angefragt“, Dependabot-PRs zusammengefasst als „Dependency Updates“
- Live-Status per Server-Sent Events: CI, Merge-Konflikte, Reviews und Kommentare
- Details direkt in der Zeile: Beschreibung, Kommentare, Änderungen (Diff mit Syntax-Highlighting), Pipeline mit Job-Logs
- Aktionen: Mergen, Schließen und Wiedereröffnen (mit Rückgängig), Reviews, Kommentare
- Projekt-Status und Sprint (GitHub Projects) sowie „Blockiert durch“ inline bearbeiten
- Issue anlegen, auch mehrere hintereinander
- Nach einem Push: Hinweis mit Dialog zum Anlegen des Pull Requests
- Benachrichtigungen, Rate-Limit-Anzeige, Tastenkürzel

**Actions** (`/actions`)
- Deine letzten Workflow-Runs über alle Repositories

## Technik

[Next.js 16](https://nextjs.org) (App Router, Cache Components) · React 19 · [Base UI](https://base-ui.com) · CSS Modules · [Shiki](https://shiki.style). GitHub wird über GraphQL und REST angesprochen. Unveränderte REST-Abfragen werden per ETag beantwortet und kosten kein Rate-Limit.

## Lokal starten

Voraussetzung: Node.js 20 oder neuer.

```bash
npm install
cp .env.example .env.local
npm run dev
```

Dann <http://localhost:3000> öffnen.

Für die lokale Entwicklung reicht ein persönlicher Token in `.env.local`: ein [klassischer Personal Access Token](https://github.com/settings/tokens) mit den Scopes `repo`, `read:org`, `project` und `notifications`.

```env
GITHUB_TOKEN=ghp_…
```

Ohne eingerichtete OAuth App nutzt `next dev` diesen Token für alle Anfragen. In Produktion wird er nie verwendet.

## Anmeldung einrichten (für den Betrieb mit mehreren Nutzern)

Jeder Nutzer meldet sich mit seinem eigenen GitHub-Account an. Alle Anfragen laufen mit seinem Token, deshalb sieht und ändert jeder nur, was er auf GitHub auch darf.

1. **OAuth App anlegen** unter [GitHub → Settings → Developer settings → OAuth Apps](https://github.com/settings/developers):
   - Homepage URL: `https://<deine-domain>`
   - Authorization callback URL: `https://<deine-domain>/auth/callback` (lokal `http://localhost:3000/auth/callback`)
2. **Client Secret erzeugen** und mit der Client ID eintragen:

   ```env
   GITHUB_CLIENT_ID=…
   GITHUB_CLIENT_SECRET=…
   SESSION_SECRET=…   # mindestens 32 Zeichen
   ```

   Ein `SESSION_SECRET` erzeugst du so:

   ```bash
   node -e "console.log(require('crypto').randomBytes(32).toString('base64url'))"
   ```

3. **Organisationen freigeben:** Hat eine Organisation den Zugriff für fremde OAuth Apps eingeschränkt, muss ein Admin die App einmal erlauben. Sonst fehlen ihre Repositories.

Eine GitHub App funktioniert ebenfalls, ihre Tokens laufen ab und werden automatisch erneuert. GitHub gibt diesen Tokens aber keinen Zugriff auf Benachrichtigungen, und die App muss in jeder Organisation installiert werden. Deshalb ist die OAuth App die empfohlene Variante.

### Umgebungsvariablen

| Variable | Pflicht | Beschreibung |
| --- | --- | --- |
| `GITHUB_CLIENT_ID` | ja | Client ID der OAuth App |
| `GITHUB_CLIENT_SECRET` | ja | Client Secret der OAuth App |
| `SESSION_SECRET` | ja | Schlüssel für die Session-Cookies, ≥ 32 Zeichen; ändern meldet alle ab |
| `APP_URL` | hinter Proxy | Öffentliche Adresse, z. B. `https://gitboard.example.com` |
| `ALLOWED_ORIGINS` | hinter Proxy | Zusätzlich erlaubte Hosts für Server Actions (kommagetrennt) |
| `ALLOWED_LOGINS` | nein | Nur diese GitHub-Logins dürfen sich anmelden (kommagetrennt) |
| `GITHUB_OAUTH_SCOPES` | nein | Standard: `repo read:org project notifications` |
| `GITHUB_TOKEN` | nein | Nur für `next dev` ohne OAuth App |
| `GITHUB_WEB_URL`, `GITHUB_GRAPHQL_URL`, `GITHUB_REST_URL` | nein | Für GitHub Enterprise |

## Hosting

```bash
npm run build
npm start
```

- **Dauerhaft laufender Node-Server**, z. B. Docker auf einem VPS, Railway oder Fly.io. Serverless-Plattformen passen nicht: Live-Stream, Hintergrund-Polling und Caches brauchen einen durchgehend laufenden Prozess.
- **Genau eine Instanz:** Caches und Poller liegen im Arbeitsspeicher.
- **HTTPS ist Pflicht:** In Produktion sind die Cookies `Secure`, und HSTS ist aktiv.

## Sicherheit

- **Login** über GitHub OAuth mit `state` (gegen CSRF) und PKCE. Nach dem Login geht es nur auf Pfade der eigenen Seite zurück.
- **Session** als Cookie mit `httpOnly`, `Secure` und `SameSite=Lax`, verschlüsselt mit AES-256-GCM. Im Browser liegt nur verschlüsselter Text. Nach 30 Tagen ist eine neue Anmeldung nötig.
- **Abmelden** widerruft den Token bei GitHub und löscht die Browser-Daten der Seite.
- **Login-Pflicht:** Der Proxy (`src/proxy.ts`) prüft jede Anfrage, zusätzlich prüft jede GitHub-Anfrage die Session selbst.
- **Keine geteilten Daten:** Caches, ETags, Poller und Benachrichtigungen sind pro Nutzer getrennt.
- **Security-Header:** CSP, HSTS, `X-Frame-Options: DENY`, `nosniff` und `Referrer-Policy`.

## Skripte

| Befehl | |
| --- | --- |
| `npm run dev` | Entwicklungsserver |
| `npm run build` | Produktions-Build |
| `npm start` | Produktionsserver |
| `npm run lint` | ESLint |
