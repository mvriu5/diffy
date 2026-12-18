# Gitboard for iPhone

React Native companion for the desktop app. The web preview uses sample data. The iPhone app uses your paired desktop.

<img src="../docs/images/mobile-home.png" width="245" alt="Dashboard"> <img src="../docs/images/mobile-chat.png" width="245" alt="Chat"> <img src="../docs/images/mobile-settings.png" width="245" alt="Pairing">

## Install

1. Download the **Gitboard-iPhone** artifact from the Gitboard iPhone workflow and unzip it. The unsigned IPA needs a signature before installation.
2. Follow the [AltStore Classic Windows guide](https://faq.altstore.io/altstore-classic/how-to-install-altstore-windows). Transfer the IPA to Files on the iPhone. Use the plus button in My Apps in AltStore Classic to select it.
3. Launch Gitboard from its own icon. With a free Apple account, [refresh the app](https://faq.altstore.io/altstore-classic/your-altstore) within seven days. Check the expiration date even if background refresh is enabled.

Alternatively, run `npx eas-cli build -p ios --profile preview` from this directory with your Expo account and Apple Developer Program credentials for an internal build. Neither path requires a public listing.

## Connect

Use the desktop build from the same branch. Sign in to GitHub. Connect both devices to the same trusted private network. Open **Settings → Mobile → Pair device**. Scan the code inside Gitboard on iPhone within two minutes. Allow the camera and local network prompts. Compare the eight characters on both screens before approving. Keep the QR code private.

The desktop listens on TCP 47831 on the private IPv4 interface selected by the default route. A VPN or guest Wi-Fi can prevent access. Allow the app on your private network if prompted. Do not forward the port to the internet.

After a desktop restart, select **Resume saved phone**. Pair again if your computer's address changes. Only one phone is saved per GitHub login. Stop mobile access ends the session. Forget saved phone also removes its credential. Removing the computer on iPhone only clears that phone's local copy.

The phone and computer store a shared device secret in Keychain and the desktop credential store. WebSocket messages use XChaCha20-Poly1305 with random nonces and per-request challenges. GitHub and model credentials stay on desktop. Treat chats, patches and agent output as sensitive data.

## Access and limits

Read access covers dashboard items, up to 100 files and 30 conversation comments per PR, the last 100 messages per chat, live agent output, diffs and Docker container status. The app refreshes while in the foreground. Background push notifications are not configured.

Enable write access on desktop to create issues in listed repositories, comment, start an agent from an issue, reply to existing chats, commit and push eligible worktree changes, or start, stop and restart containers. Agents inherit the desktop permissions. Confirm actions on the phone. Check the desktop before retrying an interrupted write.

Commit and Push appears after opening the diff for an eligible isolated branch with up to 24,000 bytes of changes. Resolve merges, existing PR updates and larger changes on desktop.

## Development

Use Node 24, then run `npm ci`, `npm run typecheck` and `npm test`. Run `npm run web` for the preview. Run `npm run screenshots` with Edge installed to capture the demo and check navigation. From the desktop directory run `cargo test mobile_interop -- --ignored` for a loopback test between the Rust endpoint and TypeScript codec.
