import { invoke } from "@tauri-apps/api/core";
import "./style.css";

const isTauri = Boolean(window.__TAURI_INTERNALS__);
const state = { providers: [], activeProviderId: null, messages: [], busy: false };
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
};

function esc(value = "") {
  return String(value).replace(/[&<>"']/g, (char) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  })[char]);
}

function activeProvider() {
  return state.providers.find(({ id }) => id === state.activeProviderId) ?? null;
}

function providerMark(kind) {
  return `<span class="provider-mark ${esc(kind)}">${kind === "ollama" ? "◎" : kind === "google" ? "✦" : kind === "anthropic" ? "A" : "◉"}</span>`;
}

function render() {
  const active = activeProvider();
  document.querySelector("#app").innerHTML = `
    <div class="shell">
      <aside class="sidebar">
        <div class="brand"><div class="brand-icon">${icon.sparkle}</div><span>bluegate</span><small>BETA</small></div>
        <button class="nav-item selected">${icon.message}<span>Workspace</span><kbd>Ctrl 1</kbd></button>
        <div class="section-label">YOUR MODELS<button class="mini-add" data-action="manage" aria-label="Add model">${icon.plus}</button></div>
        <div class="model-list">
          ${state.providers.map((provider) => `
            <button class="model-row ${provider.id === state.activeProviderId ? "active" : ""}" data-action="activate" data-id="${esc(provider.id)}">
              ${providerMark(provider.kind)}
              <span class="model-copy"><b>${esc(provider.name)}</b><small>${esc(provider.model)}</small></span>
              ${provider.id === state.activeProviderId ? '<i class="selected-dot"></i>' : ""}
            </button>`).join("")}
          ${state.providers.length ? "" : '<p class="no-models">Your connected models will show up here.</p>'}
        </div>
        <div class="sidebar-bottom">
          <div class="privacy-card">${icon.shield}<span><b>Your keys stay private</b><small>Protected by Windows Credential Manager.</small></span></div>
          <button class="nav-item manage-nav" data-action="manage">${icon.settings}<span>Manage models</span>${icon.chevron}</button>
          <div class="account"><div class="avatar">B</div><span><b>Bluegate</b><small>Personal workspace</small></span><i></i></div>
        </div>
      </aside>
      <main class="main">
        <header class="topbar"><div class="breadcrumb"><span>Workspace</span>${icon.chevron}<b>Chat</b></div><div class="topbar-actions"><span class="private-tag">${icon.shield} Private session</span><button class="top-settings" data-action="manage" title="Manage models">${icon.settings}</button></div></header>
        <section class="conversation">
          ${state.messages.length ? `<div class="messages">${state.messages.map(renderMessage).join("")}${state.busy ? '<div class="assistant-message"><div class="assistant-badge">' + icon.sparkle + '</div><div class="typing"><i></i><i></i><i></i><span>Thinking</span></div></div>' : ""}</div>` : renderWelcome(active)}
        </section>
        <footer class="composer-area">
          ${!active ? '<p class="setup-line">Connect a model to begin <button data-action="manage">Add a provider</button></p>' : ""}
          <form id="chat-form" class="composer">
            <textarea name="prompt" rows="1" placeholder="${active ? `Message ${esc(active.name)}…` : "Add a provider to start a conversation"}" ${!active || state.busy ? "disabled" : ""}></textarea>
            <div class="composer-actions"><span>Enter to send <kbd>↵</kbd> · New line <kbd>Shift ↵</kbd></span><button class="send-button" type="submit" ${!active || state.busy ? "disabled" : ""} aria-label="Send message">${icon.send}</button></div>
          </form>
          <p class="model-caption">${active ? `${esc(active.model)} · ${labels[active.kind]}${active.kind === "ollama" ? " · Runs on your device" : ""}` : "Your assistant, your choice — connect a provider to get started."}</p>
        </footer>
      </main>
      <div id="modal-root"></div>
      <div id="toast" class="toast" role="status"></div>
    </div>`;
  bindMainEvents();
}

function renderWelcome(active) {
  return `<div class="welcome">
    <div class="welcome-mark">${icon.sparkle}<i></i><i></i><i></i></div>
    <div class="eyebrow">${active ? "YOUR PRIVATE AI WORKSPACE" : "A MORE PERSONAL AI"}</div>
    <h1>${active ? "What’s on your mind?" : "Meet your AI, on your terms."}</h1>
    <p>${active ? `Chat with <b>${esc(active.name)}</b> — your conversation stays right here.` : "Bring the models you trust. Keep your keys and conversations under your control."}</p>
    <div class="prompts">
      <button data-prompt="Help me brainstorm ideas for a side project"><span class="prompt-icon lavender">✦</span><span><b>Brainstorm ideas</b><small>Start with a blank page</small></span>${icon.chevron}</button>
      <button data-prompt="Explain a tricky concept in simple terms"><span class="prompt-icon blue">⌘</span><span><b>Learn something new</b><small>Make the complex feel simple</small></span>${icon.chevron}</button>
      <button data-prompt="Help me write a clear, thoughtful email"><span class="prompt-icon peach">✎</span><span><b>Write with confidence</b><small>Get a first draft going</small></span>${icon.chevron}</button>
    </div>
  </div>`;
}

function renderMessage(message) {
  const assistant = message.role === "assistant";
  return `<article class="${assistant ? "assistant-message" : "user-message"}">
    ${assistant ? `<div class="assistant-badge">${icon.sparkle}</div>` : ""}
    <div class="message-body"><div class="message-by">${assistant ? "Bluegate assistant" : "You"}${assistant && message.model ? `<small>${esc(message.model)}</small>` : ""}</div>
    <div class="message-text">${esc(message.content).replace(/\n/g, "<br>")}</div>${message.failed ? '<small class="failed-message">Not sent · try again</small>' : ""}</div>
  </article>`;
}

function manageModal() {
  document.querySelector("#modal-root").innerHTML = `
    <div class="modal-backdrop">
      <section class="modal" role="dialog" aria-modal="true" aria-labelledby="modal-heading">
        <button class="close-modal" data-action="close" aria-label="Close">×</button>
        <div class="eyebrow">MODEL CONNECTIONS</div>
        <h2 id="modal-heading">Manage your models</h2>
        <p class="modal-intro">Connect a hosted provider with an API key, or use an Ollama model running on this PC.</p>
        <form id="provider-form">
          <label>PROVIDER<select name="kind">
            <option value="openai">OpenAI</option><option value="anthropic">Anthropic</option><option value="google">Google AI Studio</option><option value="ollama">Ollama · local</option>
          </select></label>
          <div class="form-grid">
            <label>DISPLAY NAME<input name="name" placeholder="e.g. Work assistant" maxlength="48" required></label>
            <label>MODEL<input name="model" placeholder="${defaults.openai}" required></label>
            <label class="base-url-label">BASE URL <span>(optional)</span><input name="baseUrl" placeholder="Default provider endpoint"></label>
            <label class="api-key-label">API KEY<input name="apiKey" type="password" placeholder="Paste your API key" autocomplete="off"></label>
          </div>
          <p class="security-note">${icon.shield}<span id="security-copy">Your key is stored in Windows Credential Manager and won’t be shown again.</span></p>
          <button class="primary-button" type="submit">Add model ${icon.chevron}</button>
        </form>
        ${state.providers.length ? `<div class="connected-title">CONNECTED MODELS</div><div class="connected-list">${state.providers.map((provider) => `
          <div class="connected-row" data-row="${esc(provider.id)}">
            ${providerMark(provider.kind)}<span class="connected-copy"><b>${esc(provider.name)}</b><small>${esc(provider.model)} · ${labels[provider.kind]}</small></span>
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
    try {
      sync(await invoke("set_active_provider", { providerId: button.dataset.id }));
      state.messages = [];
      render();
    } catch (error) { notify(error); }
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

function bindModalEvents() {
  const backdrop = document.querySelector(".modal-backdrop");
  backdrop?.addEventListener("click", (event) => {
    if (event.target === backdrop) closeModal();
  });
  document.querySelector(".close-modal")?.addEventListener("click", closeModal);
  const kindInput = document.querySelector("select[name='kind']");
  kindInput?.addEventListener("change", () => updateProviderForm(kindInput.value));
  updateProviderForm(kindInput?.value ?? "openai");
  document.querySelector("#provider-form")?.addEventListener("submit", addProvider);
  document.querySelectorAll("[data-action='test']").forEach((button) => button.addEventListener("click", () => testProvider(button)));
  document.querySelectorAll("[data-action='remove']").forEach((button) => button.addEventListener("click", () => removeProvider(button)));
}

function updateProviderForm(kind) {
  const local = kind === "ollama";
  const model = document.querySelector("input[name='model']");
  const key = document.querySelector("input[name='apiKey']");
  const base = document.querySelector("input[name='baseUrl']");
  model.placeholder = defaults[kind];
  model.value = defaults[kind];
  document.querySelector(".api-key-label").hidden = local;
  document.querySelector(".base-url-label").classList.toggle("ollama-endpoint", local);
  key.required = !local;
  base.placeholder = local ? "http://127.0.0.1:11434" : "Default provider endpoint";
  document.querySelector("#security-copy").textContent = local
    ? "Connects to your configured Ollama endpoint. No API key is needed."
    : "Your key is stored in Windows Credential Manager and won’t be shown again.";
}

async function addProvider(event) {
  event.preventDefault();
  const form = event.currentTarget;
  const button = form.querySelector(".primary-button");
  const formData = new FormData(form);
  const payload = {
    name: formData.get("name"),
    kind: formData.get("kind"),
    model: formData.get("model"),
    baseUrl: formData.get("baseUrl") || null,
    apiKey: formData.get("kind") === "ollama" ? null : formData.get("apiKey"),
  };
  button.disabled = true;
  button.textContent = "Saving…";
  try {
    const result = await invoke("add_provider", { provider: payload });
    sync(result);
    state.messages = [];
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
    if (!activeProvider()) state.messages = [];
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
  state.messages.push({ role: "user", content });
  textarea.value = "";
  textarea.style.height = "auto";
  state.busy = true;
  render();
  try {
    const response = await invoke("send_chat", {
      providerId: provider.id,
      messages: state.messages.filter(({ failed }) => !failed).map(({ role, content: text }) => ({ role, content: text })),
    });
    if (state.activeProviderId === provider.id) {
      state.messages.push({ role: "assistant", content: response, model: provider.model });
    }
  } catch (error) {
    if (state.activeProviderId === provider.id) {
      const failed = state.messages.at(-1);
      if (failed?.role === "user" && failed.content === content) failed.failed = true;
      notify(error);
    }
  } finally {
    state.busy = false;
    render();
    document.querySelector("textarea[name='prompt']")?.focus();
    document.querySelector(".messages")?.scrollTo({ top: 999999, behavior: "smooth" });
  }
}

function sync(result) {
  state.providers = result.providers;
  state.activeProviderId = result.activeProviderId;
}

function closeModal() {
  document.querySelector("#modal-root").innerHTML = "";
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
  render();
  if (!isTauri) {
    document.querySelector("#app").insertAdjacentHTML("beforeend", '<div class="preview-banner">Preview mode <code>npm run tauri dev</code></div>');
    return;
  }
  try {
    sync(await invoke("get_state"));
    render();
  } catch (error) { notify(error); }
}

start();
