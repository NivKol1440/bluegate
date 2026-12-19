import assert from "node:assert/strict";
import test from "node:test";
import { canConnectGoogleOAuth, createInitialState, syncAppState } from "../src/app-state.js";

test("initial state has safe OAuth defaults", () => {
  const state = createInitialState();

  assert.equal(state.googleOAuthConfigured, false);
  assert.equal(state.googleOAuthConnected, false);
  assert.equal(state.googleOAuthStorageAvailable, false);
  assert.equal(state.googleOAuthClientId, null);
  assert.equal(state.googleOAuthProjectId, null);
});

test("configuration and connection state map from backend snapshots", () => {
  const state = createInitialState();
  const setup = {
    providers: [],
    activeProviderId: null,
    googleOAuthConfigured: true,
    googleOAuthConnected: false,
    googleOAuthStorageAvailable: true,
    googleOAuthClientId: "123456789012-example.apps.googleusercontent.com",
    googleOAuthProjectId: "gemini-project-123",
  };

  syncAppState(state, setup);
  assert.equal(canConnectGoogleOAuth(state), true);
  assert.equal(state.googleOAuthConnected, false);
  assert.equal(state.googleOAuthClientId, setup.googleOAuthClientId);
  assert.equal(state.googleOAuthProjectId, setup.googleOAuthProjectId);

  syncAppState(state, { ...setup, googleOAuthConnected: true });
  assert.equal(state.googleOAuthConnected, true);
  assert.equal(canConnectGoogleOAuth(state), true);

  syncAppState(state, { ...setup, googleOAuthConnected: false });
  assert.equal(state.googleOAuthConnected, false);
  assert.equal(canConnectGoogleOAuth(state), true);
});

test("older or malformed backend results fall back to safe defaults", () => {
  const state = createInitialState();

  syncAppState(state, { providers: [] });
  assert.equal(state.googleOAuthConfigured, false);
  assert.equal(state.googleOAuthConnected, false);
  assert.equal(state.googleOAuthStorageAvailable, false);
  assert.equal(state.googleOAuthClientId, null);
  assert.equal(state.googleOAuthProjectId, null);

  syncAppState(state, null);
  assert.deepEqual(state.providers, []);
  assert.equal(state.activeProviderId, null);
  assert.equal(state.googleOAuthConfigured, false);
});
