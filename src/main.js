import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { canConnectGoogleOAuth, createInitialState, syncAppState } from "./app-state.js";
import {
  activeConversation,
  appendConversationMessage,
  createConversation,
  loadChatHistory,
  providerConversations,
  saveChatHistory,
  selectConversation,
} from "./chat-history.js";
import { normalizeSystemUsage, sparklinePoints } from "./system-metrics-view.js";
import "./style.css";

const isTauri = Boolean(window.__TAURI_INTERNALS__);
const state = createInitialState();
const systemUsage = { current: null, history: [] };
const labels = {
  openai: "OpenAI",
  anthropic: "Anthropic",
  google: "Google AI Studio",
  ollama: "Ollama · local",
};
const defaults = {
  openai: "gpt-4o-mini",
  anthropic: "claude-3-5-haiku-latest",
  google: "gemini-2.0-flash",
  ollama: "llama3.2",
};
const icon = {
  sparkle: '<svg viewBox="0 0 24 24"><path d="m12 3 1.8 6.2L20 11l-6.2 1.8L12 19l-1.8-6.2L4 11l6.2-1.8L12 3Z"/><path d="m19 15 .8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15Z"/></svg>',
  shield: '<svg viewBox="0 0 24 24"><path d="M12 22s8-4 8-11V5l-8-3-8 3v6c0 7 8 11 8 11Z"/><path d="m9 12 2 2 4-4"/></svg>',
  plus: '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>',
  send: '<svg viewBox="0 0 24 24"><path d="m21 3-7.4 18-3.8-7.8L2 9.4 21 3Z"/><path d="M9.8 13.2 15 8"/></svg>',
  chevron: '<svg viewBox="0 0 24 24"><path d="m9 18 6-6-6-6"/></svg>',
  trash: '<svg viewBox="0 0 24 24"><path d="M3 6h18M8 6V4h8v2m3 0-1 14H6L5 6m4 4v6m6-6v6"/></svg>',
  message: '<svg viewBox="0 0 24 24"><path d="M21 11.5a8.4 8.4 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.4 8.4 0 0 1-3.8-.9L3 21l1.9-5.7a8.4 8.4 0 0 1-.9-3.8A8.5 8.5 0 0 1 8.7 3.9a8.4 8.4 0 0 1 3.8-.9h.5a8.5 8.5 0 0 1 8 8v.5Z"/></svg>',
  settings: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3"/><path d="m19.4 15 .1.1 1.4 1.1-1.4 2.4-1.7-.7a8.6 8.6 0 0 1-1.7 1l-.3 1.8h-2.8l-.3-1.8a8.6 8.6 0 0 1-1.7-1l-1.7.7-1.4-2.4 1.4-1.1a7 7 0 0 1 0-2l-1.4-1.1 1.4-2.4 1.7.7a8.6 8.6 0 0 1 1.7-1l.3-1.8h2.8l.3 1.8a8.6 8.6 0 0 1 1.7 1l1.7-.7 1.4 2.4-1.4 1.1a7 7 0 0 1 0 2Z" transform="translate(-1 -1) scale(1.08)"/></svg>',
  chevronDown: '<svg viewBox="0 0 24 24"><path d="m6 9 6 6 6-6"/></svg>',
};

function esc(value = "") {
  return String(value).replace(/[&<>"']/g, (char) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  })[char]);
}

function activeProvider() {
  return state.providers.find(({ id }) => id === state.activeProviderId) ?? null;
}

function connectionLabel(provider) {
  if (provider.kind === "google" && provider.googleOAuth) return state.googleOAuthConnected ? "Google account" : "Google sign-in needed";
  if (provider.kind === "google") return "Google AI Studio API key";
  return labels[provider.kind];
}

function providerMark(kind) {
  return `<span class="provider-mark ${esc(kind)}">${kind === "ollama" ? "O" : kind === "google" ? "G" : kind === "anthropic" ? "A" : "◉"}</span>`;
}

function render() {
  const active = activeProvider();
  const conversation = activeConversation(state.chatHistory, state.activeProviderId);
  document.querySelector("#app").innerHTML = `
    <div class="shell">
      <aside class="sidebar">
        <div class="brand"><div class="brand-icon">${icon.sparkle}</div><span>xBluegate</span><small>2.0.1</small></div>
        <button class="nav-item selected">${icon.message}<span>Chat</span></button>
        <div class="section-label">MODELS<button class="mini-add" data-action="manage" aria-label="Add model">${icon.plus}</button></div>
        <div class="model-list">
          ${state.providers.map((provider) => {
    const chats = [...providerConversations(state.chatHistory, provider.id)]
      .sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt));
    const menuOpen = state.openProviderMenuId === provider.id;
    return `<div class="model-entry ${menuOpen ? "menu-open" : ""}">
      <button class="model-select ${provider.id === state.activeProviderId ? "active" : ""}" data-action="activate" data-id="${esc(provider.id)}" title="${esc(provider.name)}">
        ${providerMark(provider.kind)}
        <span class="model-copy"><b>${esc(provider.name)}</b><small>${esc(provider.model)}</small></span>
        ${provider.id === state.activeProviderId ? '<i class="selected-dot"></i>' : ""}
      </button>
      <button class="model-menu-toggle" data-action="toggle-chat-menu" data-id="${esc(provider.id)}" aria-label="Chats for ${esc(provider.name)}" aria-haspopup="menu" aria-expanded="${menuOpen}" title="Open chats">${icon.chevronDown}</button>
      ${menuOpen ? `<div class="chat-menu" role="menu" aria-label="Chats for ${esc(provider.name)}">
        <button class="new-chat-action" data-action="new-chat" data-id="${esc(provider.id)}">${icon.plus}<span>New chat</span></button>
        ${chats.length ? `<div class="chat-menu-heading">RECENT CHATS</div>${chats.map((chat) => `
          <button class="chat-menu-item ${chat.id === activeConversation(state.chatHistory, provider.id)?.id ? "selected" : ""}" data-action="select-chat" data-provider-id="${esc(provider.id)}" data-chat-id="${esc(chat.id)}" role="menuitem" title="${esc(chat.title)}">
            <span class="chat-menu-mark">${icon.message}</span><span class="chat-menu-copy"><b>${esc(chat.title)}</b><small>${chat.messages.length} ${chat.messages.length === 1 ? "message" : "messages"}</small></span>
          </button>`).join("")}` : '<p class="chat-menu-empty">No previous chats</p>'}
      </div>` : ""}
    </div>`;
  }).join("")}
          ${state.providers.length ? "" : '<p class="no-models">Your connected models will show up here.</p>'}
        </div>
        <div class="sidebar-bottom">
          <div class="privacy-card">${icon.shield}<span><b>Private by design</b><small>Your keys stay in your system keyring.</small></span></div>
          <button class="nav-item manage-nav" data-action="manage">${icon.settings}<span>Manage models</span>${icon.chevron}</button>
          <div class="account"><div class="avatar">x</div><span><b>xBluegate</b><small>Version 2.0.1</small></span><i></i></div>
        </div>
      </aside>
      <main class="main">
        <header class="topbar"><div class="breadcrumb"><b>Chat</b></div><div class="topbar-actions"><span class="private-tag">${icon.shield} Private</span><button class="top-settings" data-action="manage" title="Manage models">${icon.settings}</button></div></header>
        <section class="performance" aria-label="System usage">
          <div class="performance-heading"><div><span>THIS DEVICE</span><h2>System usage</h2><small id="device-description">${esc(deviceDescription(systemUsage.current))}</small></div><small id="system-status">Waiting for system readings…</small></div>
          <div class="system-metrics" id="system-metrics">${renderSystemMetrics()}</div>
        </section>
        <section class="conversation">
          ${conversation?.messages.length ? `<div class="messages">${conversation.messages.map(renderMessage).join("")}${state.busyConversationId === conversation.id ? '<div class="assistant-message"><div class="assistant-badge">' + icon.sparkle + '</div><div class="typing"><i></i><i></i><i></i><span>Thinking</span></div></div>' : ""}</div>` : renderWelcome(active)}
        </section>
        <footer class="composer-area">
          ${!active ? '<p class="setup-line">Connect a model to begin <button data-action="manage">Add a provider</button></p>' : ""}
          <form id="chat-form" class="composer">
            <textarea name="prompt" rows="1" placeholder="${active ? `Message ${esc(active.name)}…` : "Add a provider to start a conversation"}" ${!active || state.busy ? "disabled" : ""}></textarea>
            <div class="composer-actions"><span>Enter to send <kbd>↵</kbd> · New line <kbd>Shift ↵</kbd></span><button class="send-button" type="submit" ${!active || state.busy ? "disabled" : ""} aria-label="Send message">${icon.send}</button></div>
          </form>
          <p class="model-caption">${active ? `${esc(active.model)} · ${connectionLabel(active)}${active.kind === "ollama" ? " · Runs on your device" : ""}` : "Your assistant, your choice — connect a provider to get started."}</p>
        </footer>
      </main>
      <div id="modal-root"></div>
      <div id="toast" class="toast" role="status"></div>
    </div>`;
  bindMainEvents();
}

function renderWelcome(active) {
  return `<div class="welcome">
    <div class="welcome-mark">${icon.sparkle}</div>
    <div class="eyebrow">YOUR WORKSPACE</div>
    <h1>${active ? "What can I help with?" : "A clearer space to think."}</h1>
    <p>${active ? `Start a conversation with <b>${esc(active.name)}</b>.` : "Add a model to start chatting. Your keys stay on this device."}</p>
    <div class="prompt-heading"><span>TRY ASKING</span><b>Start with a suggestion</b></div>
    <div class="prompts">
      <button data-prompt="Help me brainstorm ideas for a side project"><span class="prompt-icon lavender">01</span><span><b>Brainstorm ideas</b><small>Start with a blank page</small></span>${icon.chevron}</button>
      <button data-prompt="Explain a tricky concept in simple terms"><span class="prompt-icon blue">02</span><span><b>Learn something new</b><small>Make the complex feel simple</small></span>${icon.chevron}</button>
      <button data-prompt="Help me write a clear, thoughtful email"><span class="prompt-icon peach">03</span><span><b>Write with confidence</b><small>Get a first draft going</small></span>${icon.chevron}</button>
    </div>
  </div>`;
}

function renderMessage(message) {
  const assistant = message.role === "assistant";
  return `<article class="${assistant ? "assistant-message" : "user-message"}">
    ${assistant ? `<div class="assistant-badge">${icon.sparkle}</div>` : ""}
    <div class="message-body"><div class="message-by">${assistant ? "xBluegate" : "You"}${assistant && message.model ? `<small>${esc(message.model)}</small>` : ""}</div>
    <div class="message-text">${esc(message.content).replace(/\n/g, "<br>")}</div>${message.failed ? '<small class="failed-message">Not sent · try again</small>' : ""}</div>
  </article>`;
}

function renderSystemMetrics() {
  const unavailable = !isTauri ? "Open the desktop app for live readings." : "Waiting for a reading…";
  const npuName = systemUsage.current?.npuName;
  const metrics = [
    { key: "cpuPercent", label: "CPU", detail: systemUsage.current?.cpuName ?? (isTauri ? "CPU model not reported." : unavailable) },
    { key: "gpuPercent", label: "GPU", detail: systemUsage.current?.gpuName ?? systemUsage.current?.gpuStatus ?? unavailable },
    { key: "npuPercent", label: "NPU", detail: npuName ? `${npuName} · ${systemUsage.current.npuStatus}` : systemUsage.current?.npuStatus ?? unavailable },
    { key: "memoryPercent", label: "Memory", detail: memoryDetails() },
  ];
  return metrics.map(({ key, label, detail }) => {
    const value = systemUsage.current?.[key];
    const points = sparklinePoints(systemUsage.history.map((sample) => sample[key]));
    return `<article class="metric-card metric-${key}">
      <div class="metric-top"><span>${label}</span><b>${value == null ? "—" : `${Math.round(value)}%`}</b></div>
      <svg class="metric-chart" viewBox="0 0 100 24" preserveAspectRatio="none" role="img" aria-label="${label} usage history">
        <path class="metric-grid" d="M0 23H100"></path>
        ${points ? `<polyline class="metric-line" points="${points}"></polyline>` : ""}
      </svg>
      <small title="${esc(detail)}">${esc(detail)}</small>
    </article>`;
  }).join("");
}

function deviceDescription(device) {
  const details = [device?.deviceModel, device?.operatingSystem, device?.architecture]
    .filter((value) => typeof value === "string" && value.trim());
  return details.length ? details.join(" · ") : "Identifying this device…";
}

function memoryDetails() {
  const current = systemUsage.current;
  if (!current || current.memoryUsedBytes == null || current.memoryTotalBytes == null) return "Memory in use";
  const gigabytes = (bytes) => `${(bytes / 1_073_741_824).toFixed(1)} GB`;
  const usage = `${gigabytes(current.memoryUsedBytes)} of ${gigabytes(current.memoryTotalBytes)}`;
  return current.memoryName ? `${current.memoryName} · ${usage}` : usage;
}

function updateSystemUsage(payload) {
  systemUsage.current = normalizeSystemUsage(payload);
  systemUsage.history.push(systemUsage.current);
  if (systemUsage.history.length > 30) systemUsage.history.shift();
  const metrics = document.querySelector("#system-metrics");
  if (metrics) metrics.innerHTML = renderSystemMetrics();
  const status = document.querySelector("#system-status");
  if (status) status.textContent = `Live · updates every 2 seconds`;
  const description = document.querySelector("#device-description");
  if (description) description.textContent = deviceDescription(systemUsage.current);
}

function manageModal() {
  document.querySelector("#modal-root").innerHTML = `
    <div class="modal-backdrop">
      <section class="modal" role="dialog" aria-modal="true" aria-labelledby="modal-heading">
        <button class="close-modal" data-action="close" aria-label="Close">×</button>
        <div class="eyebrow">MODEL CONNECTIONS</div>
        <h2 id="modal-heading">Manage models</h2>
        <p class="modal-intro">Choose a provider and add its model details.</p>
        <form id="provider-form">
          <label>PROVIDER<select name="kind">
            <option value="openai" ${state.providerFormKind === "openai" ? "selected" : ""}>OpenAI</option><option value="anthropic" ${state.providerFormKind === "anthropic" ? "selected" : ""}>Anthropic</option><option value="google" ${state.providerFormKind === "google" ? "selected" : ""}>Google AI Studio</option><option value="ollama" ${state.providerFormKind === "ollama" ? "selected" : ""}>Ollama · local</option>
          </select></label>
          <label class="google-auth-mode" hidden>GOOGLE CONNECTION<select name="googleAuthMode"><option value="api_key" ${state.googleAuthMode === "api_key" ? "selected" : ""}>API key</option><option value="oauth" ${state.googleAuthMode === "oauth" ? "selected" : ""}>Sign in with Google</option></select></label>
          <div class="form-grid">
            <label>DISPLAY NAME<input name="name" placeholder="e.g. Work assistant" maxlength="48" required></label>
            <label>MODEL<input name="model" placeholder="${defaults.openai}" required></label>
            <label class="base-url-label">BASE URL <span>(optional)</span><input name="baseUrl" placeholder="Default provider endpoint"></label>
            <label class="api-key-label">API KEY<input name="apiKey" type="password" placeholder="Paste your API key" autocomplete="off"></label>
          </div>
          <section class="google-oauth-setup" hidden aria-label="Google OAuth setup">
            <div class="oauth-heading"><span>${icon.shield}</span><div><b>Google account connection</b><small>Sign in securely in your system browser. Tokens stay in your system keyring.</small></div></div>
            <div class="oauth-fields">
              <label>DESKTOP OAUTH CLIENT ID<input name="googleClientId" maxlength="256" value="${esc(state.googleOAuthClientId ?? "")}" placeholder="123…apps.googleusercontent.com" autocomplete="off" ${state.googleOAuthConnected ? "disabled" : ""}></label>
              <label>GOOGLE CLOUD PROJECT ID<input name="googleProjectId" maxlength="30" value="${esc(state.googleOAuthProjectId ?? "")}" placeholder="my-gemini-project" autocomplete="off" ${state.googleOAuthConnected ? "disabled" : ""}></label>
            </div>
            <p class="oauth-status">${!state.googleOAuthStorageAvailable ? "Your system keyring is unavailable. Unlock or configure your desktop keyring before connecting." : state.googleOAuthConnected ? "Google account connected. Gemini requests use this Cloud project." : state.googleOAuthConfigured ? "OAuth client configured. Sign in to grant Gemini access." : "Create a Desktop app OAuth client and enable Generative Language API in your Google Cloud project."}</p>
            <div class="oauth-actions">
              <button class="secondary-button" type="button" data-action="save-google-oauth" ${state.googleOAuthConnected ? "disabled" : ""}>Save setup</button>
              <button class="google-signin-button" type="button" data-action="connect-google-oauth" ${canConnectGoogleOAuth(state) ? "" : "disabled"}>${state.googleOAuthConnected ? "Reconnect Google" : "Sign in with Google"}</button>
              ${state.googleOAuthConnected ? '<button class="disconnect-button" type="button" data-action="disconnect-google-oauth">Disconnect</button>' : ""}
            </div>
            ${state.googleOAuthConnected ? '<div class="oauth-add-model"><p>Sign-in is ready. Set a model name and optional endpoint above, then add this Gemini connection.</p><button class="primary-button" type="button" data-action="add-google-oauth-model">Add Gemini model</button></div>' : ""}
            <div class="oauth-help">Setup required once: create a Google Cloud project, enable the Generative Language API, configure the OAuth consent screen and test users, then create a <b>Desktop app</b> OAuth client. The client secret is not needed or embedded.
              <div><button type="button" data-google-page="clients">OAuth clients</button><button type="button" data-google-page="audience">Test users</button><button type="button" data-google-page="api">Enable Gemini API</button><button type="button" data-google-page="guide">OAuth guide</button></div>
            </div>
          </section>
          <p class="security-note">${icon.shield}<span id="security-copy">Your key is stored in your system keyring and won’t be shown again.</span></p>
          <button class="primary-button" type="submit">${state.googleOAuthConnected ? "Add Gemini model" : "Add model"} ${icon.chevron}</button>
        </form>
        ${state.providers.length ? `<div class="connected-title">CONNECTED MODELS</div><div class="connected-list">${state.providers.map((provider) => `
          <div class="connected-row" data-row="${esc(provider.id)}">
            ${providerMark(provider.kind)}<span class="connected-copy"><b>${esc(provider.name)}</b><small>${esc(provider.model)} · ${connectionLabel(provider)}</small></span>
            <button class="test-button" data-action="test" data-id="${esc(provider.id)}">Test</button>
            <button class="remove-button" data-action="remove" data-id="${esc(provider.id)}" aria-label="Remove ${esc(provider.name)}">${icon.trash}</button>
          </div>`).join("")}</div>` : ""}
      </section>
    </div>`;
  bindModalEvents();
}

function bindMainEvents() {
  document.querySelectorAll("[data-action='manage']").forEach((button) => button.addEventListener("click", manageModal));
  document.querySelectorAll("[data-action='activate']").forEach((button) => button.addEventListener("click", async () => {
    await activateProvider(button.dataset.id);
  }));
  document.querySelectorAll("[data-action='toggle-chat-menu']").forEach((button) => button.addEventListener("click", () => {
    state.openProviderMenuId = state.openProviderMenuId === button.dataset.id ? null : button.dataset.id;
    render();
  }));
  document.querySelectorAll("[data-action='new-chat']").forEach((button) => button.addEventListener("click", async () => {
    await openNewChat(button.dataset.id);
  }));
  document.querySelectorAll("[data-action='select-chat']").forEach((button) => button.addEventListener("click", async () => {
    await openChat(button.dataset.providerId, button.dataset.chatId);
  }));
  document.querySelectorAll("[data-prompt]").forEach((button) => button.addEventListener("click", () => {
    const textarea = document.querySelector("textarea[name='prompt']");
    if (textarea) { textarea.value = button.dataset.prompt; textarea.focus(); }
  }));
  document.querySelector("#chat-form")?.addEventListener("submit", sendMessage);
  const textarea = document.querySelector("textarea[name='prompt']");
  textarea?.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      document.querySelector("#chat-form").requestSubmit();
    }
  });
  textarea?.addEventListener("input", () => {
    textarea.style.height = "auto";
    textarea.style.height = `${Math.min(textarea.scrollHeight, 160)}px`;
  });
}

async function setActiveProvider(providerId) {
  if (state.activeProviderId !== providerId) {
    sync(await invoke("set_active_provider", { providerId }));
  }
}

function ensureConversation(providerId) {
  return activeConversation(state.chatHistory, providerId) ?? createConversation(state.chatHistory, providerId);
}

function persistChatHistory() {
  try {
    saveChatHistory(state.chatHistory, window.localStorage);
  } catch (error) {
    notify(error);
  }
}

async function activateProvider(providerId) {
  try {
    await setActiveProvider(providerId);
    ensureConversation(providerId);
    state.openProviderMenuId = null;
    persistChatHistory();
    render();
  } catch (error) { notify(error); }
}

async function openNewChat(providerId) {
  try {
    await setActiveProvider(providerId);
    createConversation(state.chatHistory, providerId);
    state.openProviderMenuId = null;
    persistChatHistory();
    render();
  } catch (error) { notify(error); }
}

async function openChat(providerId, conversationId) {
  try {
    await setActiveProvider(providerId);
    if (!selectConversation(state.chatHistory, providerId, conversationId)) {
      throw new Error("The selected chat could not be found.");
    }
    state.openProviderMenuId = null;
    persistChatHistory();
    render();
  } catch (error) { notify(error); }
}

function bindModalEvents() {
  const backdrop = document.querySelector(".modal-backdrop");
  backdrop?.addEventListener("click", (event) => {
    if (event.target === backdrop) closeModal();
  });
  document.querySelector(".close-modal")?.addEventListener("click", closeModal);
  const kindInput = document.querySelector("select[name='kind']");
  kindInput?.addEventListener("change", () => updateProviderForm(kindInput.value, kindInput.value === "google" ? state.googleAuthMode : "api_key"));
  const authMode = document.querySelector("select[name='googleAuthMode']");
  authMode?.addEventListener("change", () => updateProviderForm(kindInput.value, authMode.value));
  updateProviderForm(kindInput?.value ?? "openai", authMode?.value ?? "api_key");
  document.querySelector("#provider-form")?.addEventListener("submit", addProvider);
  document.querySelector("[data-action='save-google-oauth']")?.addEventListener("click", saveGoogleOAuthSetup);
  document.querySelector("[data-action='connect-google-oauth']")?.addEventListener("click", connectGoogleOAuth);
  document.querySelector("[data-action='disconnect-google-oauth']")?.addEventListener("click", disconnectGoogleOAuth);
  document.querySelector("[data-action='add-google-oauth-model']")?.addEventListener("click", addGoogleOAuthProvider);
  document.querySelectorAll("[data-google-page]").forEach((button) => button.addEventListener("click", () => openGooglePage(button.dataset.googlePage)));
  document.querySelectorAll("[data-action='test']").forEach((button) => button.addEventListener("click", () => testProvider(button)));
  document.querySelectorAll("[data-action='remove']").forEach((button) => button.addEventListener("click", () => removeProvider(button)));
}

function updateProviderForm(kind, authMode = "api_key") {
  const local = kind === "ollama";
  const googleOAuth = kind === "google" && authMode === "oauth";
  const providerChanged = state.providerFormKind !== kind;
  state.providerFormKind = kind;
  state.googleAuthMode = authMode;
  const model = document.querySelector("input[name='model']");
  const key = document.querySelector("input[name='apiKey']");
  const base = document.querySelector("input[name='baseUrl']");
  document.querySelector(".google-auth-mode").hidden = kind !== "google";
  document.querySelector(".google-oauth-setup").hidden = !googleOAuth;
  model.placeholder = defaults[kind];
  if (providerChanged || !model.value.trim()) model.value = defaults[kind];
  document.querySelector(".api-key-label").hidden = local || googleOAuth;
  document.querySelector(".base-url-label").hidden = googleOAuth;
  document.querySelector(".base-url-label").classList.toggle("ollama-endpoint", local);
  key.required = !local && !googleOAuth;
  base.placeholder = local ? "http://127.0.0.1:11434" : "Default provider endpoint";
  document.querySelector("#security-copy").textContent = googleOAuth
    ? "OAuth access and refresh tokens are protected by your system keyring."
    : local
    ? "Connects to your configured Ollama endpoint. No API key is needed."
    : "Your key is stored in your system keyring and won’t be shown again.";
  document.querySelector(".security-note").hidden = googleOAuth;
  document.querySelector("#provider-form > .primary-button").hidden = googleOAuth;
}

async function addProvider(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const button = form.querySelector(".primary-button");
  const formData = new FormData(form);
  if (formData.get("kind") === "google" && formData.get("googleAuthMode") === "oauth") {
    await addGoogleOAuthProvider();
    return;
  }
  const payload = {
    name: formData.get("name"),
    kind: formData.get("kind"),
    model: formData.get("model"),
    baseUrl: formData.get("baseUrl") || null,
    googleOAuth: formData.get("kind") === "google" && formData.get("googleAuthMode") === "oauth",
    apiKey: formData.get("kind") === "ollama" || (formData.get("kind") === "google" && formData.get("googleAuthMode") === "oauth") ? null : formData.get("apiKey"),
  };
  button.disabled = true;
  button.textContent = "Saving…";
  try {
    const result = await invoke("add_provider", { provider: payload });
    sync(result);
    if (activeProvider()) ensureConversation(state.activeProviderId);
    persistChatHistory();
    closeModal();
    render();
    notify("Model added securely.");
  } catch (error) {
    notify(error);
    button.disabled = false;
    button.textContent = "Add model";
  } finally {
    payload.apiKey = null;
    form.querySelector("input[name='apiKey']").value = "";
  }
}

async function addGoogleOAuthProvider() {
  if (!state.googleOAuthConnected) {
    notify("Sign in with Google before adding an OAuth-backed Gemini model.");
    return;
  }
  const form = document.querySelector("#provider-form");
  const data = new FormData(form);
  const model = String(data.get("model") || "").trim();
  const name = String(data.get("name") || "").trim();
  if (!name || !model) {
    notify("Enter a display name and model before adding Gemini.");
    form.querySelector(!name ? "input[name='name']" : "input[name='model']")?.focus();
    return;
  }
  const button = document.querySelector("[data-action='add-google-oauth-model']");
  button.disabled = true;
  button.textContent = "Adding…";
  try {
    sync(await invoke("add_provider", { provider: {
      name, kind: "google", model, googleOAuth: true, baseUrl: null, apiKey: null,
    } }));
    if (activeProvider()) ensureConversation(state.activeProviderId);
    persistChatHistory();
    closeModal();
    render();
    notify("Gemini model added.");
  } catch (error) {
    notify(error);
    button.disabled = false;
    button.textContent = "Add Gemini model";
  }
}

async function saveGoogleOAuthSetup() {
  const clientId = document.querySelector("input[name='googleClientId']").value.trim();
  const projectId = document.querySelector("input[name='googleProjectId']").value.trim();
  const button = document.querySelector("[data-action='save-google-oauth']");
  button.disabled = true;
  button.textContent = "Saving…";
  try {
    sync(await invoke("save_google_oauth_config", { setup: { clientId, projectId } }));
    manageModal();
    notify("Google OAuth setup saved.");
  } catch (error) {
    notify(error);
    button.disabled = false;
    button.textContent = "Save setup";
  }
}

async function connectGoogleOAuth() {
  if (!state.googleOAuthConfigured) {
    notify("Enter your Google Desktop OAuth client ID and Cloud project ID, then save setup.");
    document.querySelector("input[name='googleClientId']")?.focus();
    return;
  }
  const button = document.querySelector("[data-action='connect-google-oauth']");
  button.disabled = true;
  button.textContent = "Waiting for Google…";
  try {
    sync(await invoke("connect_google_oauth"));
    manageModal();
    notify("Google account connected securely.");
  } catch (error) {
    notify(error);
    button.disabled = false;
    button.textContent = "Sign in with Google";
  }
}

async function disconnectGoogleOAuth() {
  if (!window.confirm("Revoke Gemini access and remove its saved sign-in tokens from your system keyring?")) return;
  try {
    await invoke("disconnect_google_oauth");
    sync(await invoke("get_state"));
    manageModal();
    notify("Google access revoked.");
  } catch (error) { notify(error); }
}

async function openGooglePage(page) {
  try {
    await invoke("open_google_setup_page", { page });
  } catch (error) { notify(error); }
}

async function testProvider(button) {
  button.disabled = true;
  button.textContent = "Testing";
  try {
    await invoke("test_provider", { providerId: button.dataset.id });
    button.textContent = "Connected";
    button.classList.add("success");
    notify("Connection verified.");
  } catch (error) {
    button.textContent = "Failed";
    button.classList.add("failed");
    notify(error);
  }
  window.setTimeout(() => {
    if (!button.isConnected) return;
    button.textContent = "Test";
    button.disabled = false;
    button.classList.remove("success", "failed");
  }, 2200);
}

async function removeProvider(button) {
  const provider = state.providers.find(({ id }) => id === button.dataset.id);
  if (!provider || !window.confirm(`Remove ${provider.name} and delete its saved API key?`)) return;
  try {
    sync(await invoke("remove_provider", { providerId: button.dataset.id }));
    if (activeProvider()) ensureConversation(state.activeProviderId);
    persistChatHistory();
    render();
    manageModal();
    notify("Model removed.");
  } catch (error) { notify(error); }
}

async function sendMessage(event) {
  event.preventDefault();
  const textarea = event.currentTarget.querySelector("textarea");
  const content = textarea.value.trim();
  const provider = activeProvider();
  if (!content || !provider || state.busy) return;
  const conversation = ensureConversation(provider.id);
  appendConversationMessage(state.chatHistory, provider.id, conversation.id, { role: "user", content });
  const messages = conversation.messages
    .filter(({ failed }) => !failed)
    .map(({ role, content: text }) => ({ role, content: text }));
  persistChatHistory();
  textarea.value = "";
  textarea.style.height = "auto";
  state.busy = true;
  state.busyConversationId = conversation.id;
  render();
  try {
    const response = await invoke("send_chat", {
      providerId: provider.id,
      messages,
    });
    appendConversationMessage(state.chatHistory, provider.id, conversation.id, { role: "assistant", content: response, model: provider.model });
  } catch (error) {
    const failed = conversation.messages.at(-1);
    if (failed?.role === "user" && failed.content === content) failed.failed = true;
    notify(error);
  } finally {
    persistChatHistory();
    state.busy = false;
    state.busyConversationId = null;
    render();
    document.querySelector("textarea[name='prompt']")?.focus();
    document.querySelector(".messages")?.scrollTo({ top: 999999, behavior: "smooth" });
  }
}

function sync(result) {
  syncAppState(state, result);
}

function closeModal() {
  document.querySelector("#modal-root").innerHTML = "";
}

function closeProviderMenu() {
  state.openProviderMenuId = null;
  document.querySelectorAll(".model-entry.menu-open").forEach((entry) => entry.classList.remove("menu-open"));
  document.querySelectorAll(".model-menu-toggle[aria-expanded='true']").forEach((button) => button.setAttribute("aria-expanded", "false"));
  document.querySelectorAll(".chat-menu").forEach((menu) => menu.remove());
}

let toastTimeout;
function notify(error) {
  const toast = document.querySelector("#toast");
  toast.textContent = String(error);
  toast.classList.add("visible");
  window.clearTimeout(toastTimeout);
  toastTimeout = window.setTimeout(() => toast.classList.remove("visible"), 3500);
}

async function start() {
  let historyError = null;
  try {
    state.chatHistory = loadChatHistory(window.localStorage);
  } catch (error) {
    historyError = error;
  }
  render();
  document.addEventListener("pointerdown", (event) => {
    if (state.openProviderMenuId && !event.target.closest?.(".model-entry")) {
      closeProviderMenu();
    }
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && state.openProviderMenuId) {
      closeProviderMenu();
    }
  });
  if (historyError) notify(historyError);
  if (!isTauri) {
    document.querySelector("#app").insertAdjacentHTML("beforeend", '<div class="preview-banner">Preview mode <code>npm run tauri dev</code></div>');
    return;
  }
  try {
    await listen("system-usage", (event) => updateSystemUsage(event.payload));
    sync(await invoke("get_state"));
    if (activeProvider() && !activeConversation(state.chatHistory, state.activeProviderId)) {
      createConversation(state.chatHistory, state.activeProviderId);
      persistChatHistory();
    }
    render();
  } catch (error) { notify(error); }
}

start();
