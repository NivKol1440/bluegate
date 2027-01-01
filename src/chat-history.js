export const CHAT_HISTORY_KEY = "xbluegate.chat-history.v1";

function isRecord(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function validateChatHistory(value) {
  if (!isRecord(value)) throw new Error("Saved chat history has an invalid format.");

  for (const [providerId, providerHistory] of Object.entries(value)) {
    if (!providerId
      || !isRecord(providerHistory)
      || (providerHistory.activeConversationId !== null && typeof providerHistory.activeConversationId !== "string")
      || !Array.isArray(providerHistory.conversations)) {
      throw new Error("Saved chat history has an invalid format.");
    }

    for (const conversation of providerHistory.conversations) {
      if (!isRecord(conversation)
        || typeof conversation.id !== "string"
        || typeof conversation.title !== "string"
        || typeof conversation.createdAt !== "string"
        || typeof conversation.updatedAt !== "string"
        || !Array.isArray(conversation.messages)) {
        throw new Error("Saved chat history has an invalid conversation.");
      }
      for (const message of conversation.messages) {
        if (!isRecord(message)
          || !["user", "assistant"].includes(message.role)
          || typeof message.content !== "string"
          || (message.model !== undefined && typeof message.model !== "string")
          || (message.failed !== undefined && typeof message.failed !== "boolean")) {
          throw new Error("Saved chat history has an invalid message.");
        }
      }
    }
  }
  return value;
}

export function loadChatHistory(storage) {
  const saved = storage.getItem(CHAT_HISTORY_KEY);
  if (saved === null) return {};

  try {
    return validateChatHistory(JSON.parse(saved));
  } catch (error) {
    throw new Error(`Could not restore saved chats: ${error.message}`);
  }
}

export function saveChatHistory(history, storage) {
  storage.setItem(CHAT_HISTORY_KEY, JSON.stringify(validateChatHistory(history)));
}

export function providerConversations(history, providerId) {
  return history[providerId]?.conversations ?? [];
}

export function activeConversation(history, providerId) {
  const providerHistory = history[providerId];
  if (!providerHistory?.activeConversationId) return null;
  return providerHistory.conversations.find(({ id }) => id === providerHistory.activeConversationId) ?? null;
}

export function createConversation(history, providerId, id = crypto.randomUUID(), now = new Date().toISOString()) {
  if (!providerId) throw new Error("A model is required to create a chat.");
  const providerHistory = history[providerId] ??= { activeConversationId: null, conversations: [] };
  const conversation = { id, title: "New chat", messages: [], createdAt: now, updatedAt: now };
  providerHistory.conversations.unshift(conversation);
  providerHistory.activeConversationId = id;
  return conversation;
}

export function selectConversation(history, providerId, conversationId) {
  const providerHistory = history[providerId];
  if (!providerHistory?.conversations.some(({ id }) => id === conversationId)) return false;
  providerHistory.activeConversationId = conversationId;
  return true;
}

export function appendConversationMessage(history, providerId, conversationId, message, now = new Date().toISOString()) {
  const conversation = providerConversations(history, providerId).find(({ id }) => id === conversationId);
  if (!conversation) throw new Error("The selected chat could not be found.");

  conversation.messages.push(message);
  if (message.role === "user" && conversation.title === "New chat") {
    const title = message.content.replace(/\s+/g, " ").trim();
    conversation.title = title.length > 48 ? `${title.slice(0, 47).trimEnd()}…` : title || "New chat";
  }
  conversation.updatedAt = now;
  return conversation;
}
