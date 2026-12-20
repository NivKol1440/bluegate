# Bluegate

Bluegate is a Windows desktop AI workspace built with a lightweight Tauri shell and a web interface. It supports OpenAI, Anthropic, Google AI Studio, and local models served by Ollama. Gemini supports both an API key and Google account authorization.

## Requirements

- Windows 10 or later
- Node.js 20+
- Rust stable and Visual Studio Build Tools with **Desktop development with C++**
- WebView2 Runtime (included with current Windows 10/11 installations)
- For local models: [Ollama for Windows](https://ollama.com/download) and a pulled model

## Run in development

Install Rust from [rustup.rs](https://rustup.rs/), Node.js, and the Visual Studio C++ build tools. Then, from the project folder:

```powershell
npm install
npm run tauri dev
```

The first Rust build downloads Tauri and provider-client dependencies.

## Build an installer

```powershell
npm install
npm run tauri build
```

Installers are written under `src-tauri/target/release/bundle/`.

## Publish a Windows release on GitHub

Update the app version in `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, then commit the changes and push a version tag:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

The **Release Windows app** GitHub Actions workflow builds the MSI and NSIS installers and uploads them to a draft GitHub Release. Review the draft and publish it when ready. The workflow needs the repository's default `GITHUB_TOKEN` with permission to create releases; no extra secret is required.

## Connect a model

Open **Manage models**, select a provider, choose a model, and add a display name. Hosted providers require an API key from the provider. Bluegate stores each key in **Windows Credential Manager**; the settings file contains provider name, model, and optional endpoint only. Keys are not returned to the frontend after storage. Remove a provider to delete its saved credential.

### Sign in with Google for Gemini

Google sign-in here **connects a Google account to Gemini**; it is not a Bluegate account login. OAuth uses Google's system-browser consent flow, a loopback callback, one-time `state` validation, and PKCE. The OAuth access and refresh tokens are stored in Windows Credential Manager. OAuth client ID and Cloud project ID are configuration metadata; no OAuth client secret is embedded or required for this desktop flow. Existing Google AI Studio API-key connections continue to work as an alternative.

Google OAuth requires a one-time setup in a Google Cloud project that you control:

1. Open [Google Cloud API Library](https://console.developers.google.com/apis/library/generativelanguage.googleapis.com), choose your project, and enable **Generative Language API**.
2. In [Google Auth Platform](https://console.developers.google.com/auth/overview), configure the OAuth consent screen. Set **Audience** to **External** for personal Google accounts and add your account under **Test users** while the app is in testing.
3. In [OAuth clients](https://console.developers.google.com/auth/clients), create an OAuth client with application type **Desktop app**. Copy its **Client ID** (the value ending in `apps.googleusercontent.com`); do not put the client secret into Bluegate.
4. In Bluegate, open **Manage models → Google AI Studio → Sign in with Google**. Enter the OAuth Desktop client ID and the exact Cloud **project ID** (not its display name), then choose **Save setup**. Choose **Sign in with Google**, review Google's consent prompt, and return to Bluegate after the browser confirms connection. Bluegate starts a temporary listener on `127.0.0.1` using an available port; use a Desktop app client, not a Web app client.
5. Set the Gemini model and display name, then choose **Add Gemini model**. Use **Test** to check authorization and API access. **Disconnect** revokes the Google grant and removes the saved local tokens. To change the OAuth client or Cloud project, disconnect first.

OAuth asks Google for `cloud-platform` and `generative-language.retriever` scopes and sends the configured project as `x-goog-user-project`. During testing, Google may display an unverified-app warning; only continue if you trust the OAuth client and recognize the project you configured. Google test-user restrictions, API enablement, OAuth consent, project quota/billing settings (if Google requires them), and any app verification are managed in your own Google Cloud project.

For OAuth trouble, first use **Test** and follow the message: confirm the selected project has Generative Language API enabled, the signed-in account is listed as a test user, the client ID is a **Desktop app** client from that project, and the system date/time is correct. If sign-in times out, retry and finish consent before the five-minute callback expires. If the Google account grant or app setup changed, disconnect and sign in again. Google may require verification before broader public distribution.

For Ollama, install it, start its service, and pull a model first:

```powershell
ollama pull llama3.2
```

Add an Ollama connection using the model you pulled. The default local endpoint is `http://127.0.0.1:11434`; no API key is needed. **Test** checks provider reachability and authentication (or the local Ollama server) without sending a chat prompt.

## Privacy notes

- API keys and Google OAuth access/refresh tokens are stored in the signed-in Windows user's Credential Manager vault through the Windows-native keyring backend. Client ID and project ID are non-secret settings stored in the app settings file.
- Provider settings store metadata only; conversation history is held in memory for the current app session.
- Hosted model requests go directly from the desktop backend to the selected provider. Ollama requests go to the configured endpoint.

## MVP scope

Chat is non-streaming and keeps the current conversation in memory. Models and API keys can be added, tested, activated, and removed. Google OAuth uses a user-owned Desktop app client and requires the one-time Google Cloud setup above. Custom HTTP(S) endpoints are supported.
