# xBluegate

xBluegate 3.0.0 is a Windows, macOS, and Linux desktop AI workspace built with a lightweight Tauri shell and a web interface. It identifies the computer model, OS, and architecture, and shows system usage. It supports OpenAI, Anthropic, Google AI Studio, and local models served by Ollama. Gemini supports both an API key and Google account authorization.

## Requirements

- Node.js 20+
- Rust stable
- **Windows:** Windows 10 or later, Visual Studio Build Tools with **Desktop development with C++**, and WebView2 Runtime
- **macOS:** Xcode Command Line Tools
- **Linux:** a Debian/Ubuntu-based desktop with WebKitGTK 4.1 and a Secret Service keyring such as GNOME Keyring or KWallet
- For local models: [Ollama](https://ollama.com/download) and a pulled model

## Run in development

Install Rust from [rustup.rs](https://rustup.rs/) and Node.js. Install the native build tools for your platform (Visual Studio C++ build tools on Windows, Xcode Command Line Tools on macOS, or the Linux packages below), then from the project folder:

```sh
npm install
npm run tauri dev
```

The first Rust build downloads Tauri and provider-client dependencies.

## Build desktop installers

On Windows:
```powershell
npm install
npm run tauri build
```

On macOS, install Xcode Command Line Tools and build a DMG:
```sh
npm ci
npm run tauri build -- --bundles dmg
```

On Ubuntu, install Tauri's native build dependencies, then build Linux packages:
```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential curl file libayatana-appindicator3-dev libdbus-1-dev \
  libssl-dev libwebkit2gtk-4.1-dev libxdo-dev patchelf librsvg2-dev wget xdg-utils
npm ci
npm run tauri build -- --bundles appimage,deb
```

Installers are written under `src-tauri/target/release/bundle/`.

## Publish desktop releases on GitHub

Set the same version in `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`, then push a version tag:

```powershell
git tag v3.0.0
git push origin v3.0.0
```

The **Release desktop apps** GitHub Actions workflow builds Windows MSI/NSIS installers, macOS DMGs for Apple Silicon and Intel, and Linux AppImage/DEB packages in parallel, then uploads them to a draft GitHub Release. The workflow needs the repository's default `GITHUB_TOKEN` with permission to create releases; no extra secret is required.

The macOS DMG is unsigned and not notarized by default; distribution without Gatekeeper warnings requires Apple Developer signing and notarization credentials.

## Connect a model

Open **Manage models**, select a provider, choose a model, and add a display name. Hosted providers require an API key from the provider. xBluegate stores each key in the system keyring (Windows Credential Manager, macOS Keychain, or Linux Secret Service); the settings file contains provider name, model, and optional endpoint only. Keys are not returned to the frontend after storage. Remove a provider to delete its saved credential.

### Sign in with Google for Gemini

Google sign-in here **connects a Google account to Gemini**; it is not an xBluegate account login. OAuth uses Google's system-browser consent flow, a loopback callback, one-time `state` validation, and PKCE. The OAuth access and refresh tokens are stored in the system keyring. OAuth client ID and Cloud project ID are configuration metadata; no OAuth client secret is embedded or required for this desktop flow. Existing Google AI Studio API-key connections continue to work as an alternative.

Google OAuth requires a one-time setup in a Google Cloud project that you control:

1. Open [Google Cloud API Library](https://console.developers.google.com/apis/library/generativelanguage.googleapis.com), choose your project, and enable **Generative Language API**.
2. In [Google Auth Platform](https://console.developers.google.com/auth/overview), configure the OAuth consent screen. Set **Audience** to **External** for personal Google accounts and add your account under **Test users** while the app is in testing.
3. In [OAuth clients](https://console.developers.google.com/auth/clients), create an OAuth client with application type **Desktop app**. Copy its **Client ID** (the value ending in `apps.googleusercontent.com`); do not put the client secret into xBluegate.
4. In xBluegate, open **Manage models → Google AI Studio → Sign in with Google**. Enter the OAuth Desktop client ID and the exact Cloud **project ID** (not its display name), then choose **Save setup**. Choose **Sign in with Google**, review Google's consent prompt, and return to xBluegate after the browser confirms connection. xBluegate starts a temporary listener on `127.0.0.1` using an available port; use a Desktop app client, not a Web app client.
5. Set the Gemini model and display name, then choose **Add Gemini model**. Use **Test** to check authorization and API access. **Disconnect** revokes the Google grant and removes the saved local tokens. To change the OAuth client or Cloud project, disconnect first.

OAuth asks Google for `cloud-platform` and `generative-language.retriever` scopes and sends the configured project as `x-goog-user-project`. During testing, Google may display an unverified-app warning; only continue if you trust the OAuth client and recognize the project you configured. Google test-user restrictions, API enablement, OAuth consent, project quota/billing settings (if Google requires them), and any app verification are managed in your own Google Cloud project.

For OAuth trouble, first use **Test** and follow the message: confirm the selected project has Generative Language API enabled, the signed-in account is listed as a test user, the client ID is a **Desktop app** client from that project, and the system date/time is correct. If sign-in times out, retry and finish consent before the five-minute callback expires. If the Google account grant or app setup changed, disconnect and sign in again. Google may require verification before broader public distribution.

For Ollama, install it, start its service, and pull a model first:

```powershell
ollama pull llama3.2
```

Add an Ollama connection using the model you pulled. The default local endpoint is `http://127.0.0.1:11434`; no API key is needed. **Test** checks provider reachability and authentication (or the local Ollama server) without sending a chat prompt.

## Privacy notes

- API keys and Google OAuth access/refresh tokens are stored in the operating system's keyring backend (Windows Credential Manager, macOS Keychain, or Linux Secret Service). Client ID and project ID are non-secret settings stored in the app settings file.
- Chat history is saved locally on this device and separated by model; it is not synced to xBluegate or another service.
- Hosted model requests go directly from the desktop backend to the selected provider. Ollama requests go to the configured endpoint.

## System usage

xBluegate 3.0.0 shows the detected computer model, operating-system version, and architecture, plus live system-wide CPU, GPU, NPU, and memory usage with short history graphs. It also shows processor, graphics, NPU, and memory details when the operating system reports them. GPU utilization is read from Windows GPU Engine counters or Linux AMD/NVIDIA drivers; macOS GPU utilization is not currently exposed. NPU readings appear only when Windows provides an NPU Engine counter; unsupported hardware and platforms are shown as unavailable, not as zero.

## MVP scope

Chat is non-streaming and keeps the current conversation in memory. Models and API keys can be added, tested, activated, and removed. Google OAuth uses a user-owned Desktop app client and requires the one-time Google Cloud setup above. Custom HTTP(S) endpoints are supported.
