# Gitboard for iPhone

React Native companion for the desktop app. The web preview uses sample data. The iPhone app uses your paired desktop.

<img src="../docs/images/mobile-home.png" width="245" alt="Dashboard"> <img src="../docs/images/mobile-chat.png" width="245" alt="Chat"> <img src="../docs/images/mobile-settings.png" width="245" alt="Pairing">

## Source and compatibility

Restored from `origin/mobile/iphone` at `7bbca25c`. The app retains the original Gitboard identity and pairing protocol. The desktop on `main` has no pairing endpoint. Use the matching desktop revision for device testing. The web preview works independently.

## Development

With Node 24, run these commands in `mobile/`.

```sh
npm ci
npm run typecheck
npm test
npm run web
```

Run `npm run screenshots` with Edge installed to export the web preview, check navigation and regenerate the screenshots. Expo writes generated builds to the ignored `dist/` directory.

## Connect

Use the desktop build from the same branch. Sign in to GitHub. Connect both devices to the same trusted private network. Open **Settings → Mobile → Pair device**. Scan the code inside Gitboard on iPhone within two minutes. Allow the camera and local network prompts. Compare the eight characters on both screens before approving. Keep the QR code private.

The desktop listens on TCP 47831 on the private IPv4 interface selected by the default route. A VPN or guest Wi-Fi can prevent access. Allow the app on your private network if prompted. Do not forward the port to the internet.

After a desktop restart, select **Resume saved phone**. Pair again if your computer's address changes. Only one phone is saved per GitHub login. Stop mobile access ends the session. Forget saved phone also removes its credential. Removing the computer on iPhone only clears that phone's local copy.

The phone and computer store a shared device secret in Keychain and the desktop credential store. WebSocket messages use XChaCha20-Poly1305 with random nonces and per-request challenges. GitHub and model credentials stay on desktop. Treat chats, patches and agent output as sensitive data.

## Access and limits

Read access covers dashboard items, up to 100 files and 30 conversation comments per PR, the last 100 messages per chat, live agent output, diffs and Docker container status. The app refreshes while in the foreground. Background push notifications are not configured.

Enable write access on desktop to create issues in listed repositories, comment, start an agent from an issue, reply to existing chats, commit and push eligible worktree changes, or start, stop and restart containers. Agents inherit the desktop permissions. Confirm actions on the phone. Check the desktop before retrying an interrupted write.

If the last completed reply ends in one inline question, approval or choice card, the phone displays its options. With write access, tap an option to draft an editable message. Review the text, tap **Send** and confirm. The app checks the current question again before sending. These are ordinary chat replies. Desktop tool permissions, pausing and stopping a running agent still require the computer.

Commit and Push appears after opening the diff for an eligible isolated branch with up to 24,000 bytes of changes. Resolve merges, existing PR updates and larger changes on desktop.
