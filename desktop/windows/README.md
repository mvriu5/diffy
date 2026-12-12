# Gitboard for the Microsoft Store

The Desktop workflow builds a Windows x64 MSIX with the GPUI executable,
Start menu icons and GitHub CLI 2.107.0 with its MIT license. The package
uses the CLI for device authorization and GitHub API calls. Existing CLI
credentials for github.com can be reused. Signing in may change the active
CLI account. Do not enter a device code from anyone else.

## Build and verify

Pushes to main and pull requests touching desktop code or the build workflow
produce a **Preview** package. It uses a test identity. Both Preview and
Store outputs are unsigned. They cannot be installed directly on a machine
requiring trusted signatures. Keep Windows security protections enabled.

To reproduce the build in PowerShell 7 with Rust stable, MSVC and the Windows
SDK installed, run from the repository root:

```powershell
npm ci
node desktop/build-ui.mjs
node desktop/test-ui.mjs
cd desktop
cargo build --release --locked
./windows/package.ps1
```

The script verifies the GitHub CLI archive against a pinned SHA-256,
runs MakeAppx with validation enabled and compares every unpacked file with
its input. Outputs are under `desktop/target/msix/`. These checks do not
replace the Windows App Certification Kit or a launch test.

## Prepare a Store submission

1. In [Partner Center](https://partner.microsoft.com/dashboard), create an
   MSIX app and reserve its name. Open **Product management → Product identity**.
2. In GitHub **Settings → Secrets and variables → Actions → Variables**,
   add these repository variables. Use exact values including punctuation.

   | Variable | Partner Center value |
   | --- | --- |
   | `MSIX_NAME` | Package/Identity/Name |
   | `MSIX_PUBLISHER` | Package/Identity/Publisher including CN= |
   | `MSIX_PUBLISHER_DISPLAY_NAME` | Package/Properties/PublisherDisplayName |
   | `MSIX_DISPLAY_NAME` | Reserved product name |

3. In **Actions → Desktop → Run workflow**, select main and enable the
   Partner Center build. The workflow fails if any identity field is missing.
   The package version is `1.0.<workflow run number>.0`. Start a new run for
   each submission. Rerunning the same job preserves its version.
4. Extract the **Gitboard-MSIX-Store-X64** artifact. Upload the .msix in
   Partner Center under **Packages**. No signing key is needed in GitHub.
   Microsoft signs the package after certification. Nothing is published by CI.
5. Explain the restricted `runFullTrust` capability to reviewers. Gitboard
   is a native Win32 GPUI desktop app that runs its packaged GitHub CLI
   helper for browser sign-in and credential storage. It displays the shared
   dashboard in WebView2 using a bundled, loopback-only Node process. Include
   sign-in instructions, a privacy policy, screenshots and the German listing.
   Use a private audience for an initial test if desired.

Verify the Store installation from the Start menu on Windows x64. With no
separate gh installation, sign in through the browser, check Todos, Reviews
and Actions, then restart and verify that the account is still available.
