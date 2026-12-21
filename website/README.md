# Diffy website

Run `npm ci` and `npm run dev` from this directory. Vite serves the landing page at `/` and the installers at `/download/`. Both pages use the Geist fonts in `fonts/` with licenses in `public/`.

For a Git deployment, select `website/` as the project root, run `npm ci` and `npm run build`, and publish `dist/` relative to that root.

Run `npm run build` to produce the static site in `dist/`. Serve that directory at the origin root with directory indexes enabled. Use `npm run preview` to inspect the production build locally.

## Browser checks

Run `npm test` with Edge installed, or set `BROWSER_CHANNEL=chrome` for Chrome. The tests build and serve the site, exercise the demo, check four viewport widths and simulate both published and missing releases.

## Publishing installers

The download page reads the latest public GitHub release. When a matching asset is uploaded, its card links directly to the versioned installer. The asset names must match `desktop/src/native/updates.rs` and the desktop workflow.

- `Diffy-macOS-ARM64.pkg`
- `Diffy-Windows-X64-Setup.exe`

Without a public release, the home page offers previews and the download page links to successful **Desktop** runs on `main`. Its instructions name the `Installer-macOS` and `Installer-Windows` artifacts, so update `main.js` if the workflow renames them. The buttons switch to downloads once a release contains the matching installer.

The GitHub repository still uses the original slug. If it moves, update the links in both HTML files, `main.js`, the desktop updater and the project README together.

## Interactive examples

The buttons above the preview start short tours defined in `tour.js`. Each stop selects a control inside the preview, so check the tours when you change it.

The dashboard uses local examples. Search, navigation, reviews, Docker controls and issue creation never modify GitHub or local services. Notes and chat drafts live in the current page. The chat matches example prompts to local replies. Try “Compare build times in a chart” or “Split this across parallel agents”.
