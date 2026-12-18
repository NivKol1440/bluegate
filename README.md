# Bluegate

Bluegate is a Windows desktop AI workspace built with a lightweight Tauri shell and a web interface. It supports OpenAI, Anthropic, Google AI Studio, and local models served by Ollama.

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

## Connect a model

Open **Manage models**, select a provider, choose a model, and add a display name. Hosted providers require an API key from the provider. Bluegate stores each key in **Windows Credential Manager**; the settings file contains provider name, model, and optional endpoint only. Keys are not returned to the frontend after storage. Remove a provider to delete its saved credential.

For Ollama, install it, start its service, and pull a model first:

```powershell
ollama pull llama3.2
```

Add an Ollama connection using the model you pulled. The default local endpoint is `http://127.0.0.1:11434`; no API key is needed. **Test** checks provider reachability and authentication (or the local Ollama server) without sending a chat prompt.

## Privacy notes

- API keys are stored in the signed-in Windows user's Credential Manager vault through the Windows-native keyring backend.
- Provider settings store metadata only; conversation history is held in memory for the current app session.
- Hosted model requests go directly from the desktop backend to the selected provider. Ollama requests go to the configured endpoint.

## MVP scope

Chat is non-streaming and keeps the current conversation in memory. Models and API keys can be added, tested, activated, and removed. Custom HTTP(S) endpoints are supported.
