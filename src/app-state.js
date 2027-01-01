export function createInitialState() {
  return {
    providers: [],
    activeProviderId: null,
    busy: false,
    busyConversationId: null,
    chatHistory: {},
    openProviderMenuId: null,
    providerFormKind: "openai",
    googleAuthMode: "api_key",
    googleOAuthConfigured: false,
    googleOAuthConnected: false,
    googleOAuthStorageAvailable: false,
    googleOAuthClientId: null,
    googleOAuthProjectId: null,
  };
}

export function canConnectGoogleOAuth(state) {
  return state.googleOAuthConfigured && state.googleOAuthStorageAvailable;
}

export function syncAppState(state, result) {
  const snapshot = result && typeof result === "object" ? result : {};
  state.providers = Array.isArray(snapshot.providers) ? snapshot.providers : [];
  state.activeProviderId = typeof snapshot.activeProviderId === "string" ? snapshot.activeProviderId : null;
  state.googleOAuthConfigured = snapshot.googleOAuthConfigured === true;
  state.googleOAuthConnected = snapshot.googleOAuthConnected === true;
  state.googleOAuthStorageAvailable = snapshot.googleOAuthStorageAvailable === true;
  state.googleOAuthClientId = typeof snapshot.googleOAuthClientId === "string" ? snapshot.googleOAuthClientId : null;
  state.googleOAuthProjectId = typeof snapshot.googleOAuthProjectId === "string" ? snapshot.googleOAuthProjectId : null;
}
