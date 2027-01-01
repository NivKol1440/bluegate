import assert from "node:assert/strict";
import test from "node:test";
import {
  CHAT_HISTORY_KEY,
  activeConversation,
  appendConversationMessage,
  createConversation,
  loadChatHistory,
  providerConversations,
  saveChatHistory,
  selectConversation,
} from "../src/chat-history.js";

function createStorage(saved = null) {
  let value = saved;
  return {
    getItem: () => value,
    setItem: (key, next) => {
      assert.equal(key, CHAT_HISTORY_KEY);
      value = next;
    },
    get value() { return value; },
  };
}

test("chat histories and active conversations stay separate by model", () => {
  const history = {};
  const openAiChat = createConversation(history, "openai", "chat-1", "2026-01-01T00:00:00Z");
  appendConversationMessage(history, "openai", openAiChat.id, { role: "user", content: "Plan a trip" });
  const anthropicChat = createConversation(history, "anthropic", "chat-2", "2026-01-02T00:00:00Z");

  assert.equal(activeConversation(history, "openai").id, "chat-1");
  assert.equal(activeConversation(history, "anthropic").id, "chat-2");
  assert.equal(providerConversations(history, "openai").length, 1);
  assert.equal(providerConversations(history, "anthropic").length, 1);
});

test("new conversations can be selected and titles come from the first user prompt", () => {
  const history = {};
  const older = createConversation(history, "openai", "older", "2026-01-01T00:00:00Z");
  appendConversationMessage(history, "openai", older.id, { role: "user", content: "  Summarize   this report  " });
  const newer = createConversation(history, "openai", "newer", "2026-01-02T00:00:00Z");

  assert.equal(newer.title, "New chat");
  assert.equal(selectConversation(history, "openai", older.id), true);
  assert.equal(activeConversation(history, "openai").title, "Summarize this report");
  assert.equal(selectConversation(history, "openai", "missing"), false);
  assert.equal(providerConversations(history, "openai").length, 2);
});

test("chat history round-trips through local storage and rejects malformed data", () => {
  const history = {};
  const chat = createConversation(history, "openai", "chat-1", "2026-01-01T00:00:00Z");
  appendConversationMessage(history, "openai", chat.id, { role: "user", content: "Question?" });
  const storage = createStorage();

  saveChatHistory(history, storage);
  assert.deepEqual(loadChatHistory(storage), history);
  assert.throws(() => loadChatHistory(createStorage("{")), /Could not restore saved chats/);
  assert.throws(() => saveChatHistory({
    openai: { activeConversationId: null, conversations: [{ id: "bad" }] },
  }, storage), /invalid conversation/);
});
