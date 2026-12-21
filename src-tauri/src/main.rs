#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod system_metrics;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use keyring::Entry;
use rand::{rngs::OsRng, RngCore};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

const KEYRING_SERVICE: &str = "com.bluegate.desktop";
const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
const GOOGLE_OAUTH_ACCOUNT: &str = "google-oauth-tokens";
const GOOGLE_OAUTH_SCOPES: &str = "https://www.googleapis.com/auth/cloud-platform https://www.googleapis.com/auth/generative-language.retriever";
const OAUTH_CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);
const GOOGLE_OAUTH_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ProviderKind {
    Openai,
    Anthropic,
    Google,
    Ollama,
}

impl ProviderKind {
    fn is_hosted(self) -> bool {
        !matches!(self, Self::Ollama)
    }

    fn default_model(self) -> &'static str {
        match self {
            Self::Openai => "gpt-4o-mini",
            Self::Anthropic => "claude-3-5-haiku-latest",
            Self::Google => "gemini-2.0-flash",
            Self::Ollama => "llama3.2",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ProviderRecord {
    id: String,
    name: String,
    kind: ProviderKind,
    model: String,
    base_url: Option<String>,
    #[serde(default, rename = "googleOAuth", alias = "google_oauth")]
    google_oauth: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewProvider {
    name: String,
    kind: ProviderKind,
    model: String,
    base_url: Option<String>,
    api_key: Option<String>,
    #[serde(default, rename = "googleOAuth")]
    google_oauth: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicProvider {
    id: String,
    name: String,
    kind: ProviderKind,
    model: String,
    base_url: Option<String>,
    #[serde(rename = "googleOAuth")]
    google_oauth: bool,
}

#[derive(Default, Deserialize, Serialize)]
struct AppConfig {
    providers: Vec<ProviderRecord>,
    active_provider_id: Option<String>,
    #[serde(default)]
    google_oauth: GoogleOAuthConfig,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppState {
    providers: Vec<PublicProvider>,
    active_provider_id: Option<String>,
    #[serde(rename = "googleOAuthConfigured")]
    google_oauth_configured: bool,
    #[serde(rename = "googleOAuthConnected")]
    google_oauth_connected: bool,
    #[serde(rename = "googleOAuthStorageAvailable")]
    google_oauth_storage_available: bool,
    #[serde(rename = "googleOAuthClientId")]
    google_oauth_client_id: Option<String>,
    #[serde(rename = "googleOAuthProjectId")]
    google_oauth_project_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct GoogleOAuthConfig {
    client_id: Option<String>,
    project_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleOAuthSetup {
    client_id: String,
    project_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct GoogleOAuthTokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: u64,
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "Could not access the application settings folder.")?;
    fs::create_dir_all(&dir).map_err(|_| "Could not create the application settings folder.")?;
    Ok(dir.join("providers.json"))
}

fn read_config(app: &AppHandle) -> Result<AppConfig, String> {
    match fs::read(config_path(app)?) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "Provider settings could not be read.".to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(_) => Err("Provider settings could not be read.".to_string()),
    }
}

fn write_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|_| "Provider settings could not be saved.".to_string())?;
    fs::write(config_path(app)?, bytes)
        .map_err(|_| "Provider settings could not be saved.".to_string())
}

fn credential_entry(provider_id: &str) -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, provider_id)
        .map_err(|_| "System keyring is unavailable.".to_string())
}

fn google_oauth_entry() -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, GOOGLE_OAUTH_ACCOUNT)
        .map_err(|_| "System keyring is unavailable.".to_string())
}

fn public_state(config: AppConfig) -> AppState {
    let providers = config
        .providers
        .into_iter()
        .map(|provider| PublicProvider {
            id: provider.id,
            name: provider.name,
            kind: provider.kind,
            model: provider.model,
            base_url: provider.base_url,
            google_oauth: provider.google_oauth,
        })
        .collect();
    let (google_oauth_storage_available, google_oauth_connected) = match google_oauth_entry() {
        Ok(entry) => match entry.get_password() {
            Ok(serialized) => serde_json::from_str::<GoogleOAuthTokens>(&serialized)
                .map(|tokens| (true, valid_google_tokens(&tokens)))
                .unwrap_or((true, false)),
            Err(keyring::Error::NoEntry) => (true, false),
            Err(_) => (false, false),
        },
        Err(_) => (false, false),
    };
    AppState {
        providers,
        active_provider_id: config.active_provider_id,
        google_oauth_configured: validate_google_oauth_config(&config.google_oauth).is_ok(),
        google_oauth_connected,
        google_oauth_storage_available,
        google_oauth_client_id: config.google_oauth.client_id,
        google_oauth_project_id: config.google_oauth.project_id,
    }
}

fn valid_google_tokens(tokens: &GoogleOAuthTokens) -> bool {
    !tokens.access_token.is_empty()
        && tokens.expires_at > 0
        && tokens
            .refresh_token
            .as_deref()
            .is_some_and(|token| !token.is_empty())
}

fn validate_google_oauth_config(config: &GoogleOAuthConfig) -> Result<(), &'static str> {
    let client_id = config.client_id.as_deref().unwrap_or("").trim();
    let project_id = config.project_id.as_deref().unwrap_or("").trim();
    let client_prefix = client_id
        .strip_suffix(".apps.googleusercontent.com")
        .unwrap_or("");
    if client_id.len() > 256
        || client_prefix.len() < 12
        || !client_prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("Enter the OAuth client ID for a Google Cloud Desktop app.");
    }
    if project_id.len() < 6
        || project_id.len() > 30
        || !project_id.as_bytes()[0].is_ascii_lowercase()
        || !project_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        || project_id.starts_with('-')
        || project_id.ends_with('-')
    {
        return Err("Enter a valid Google Cloud project ID (6-30 lowercase characters, starting with a letter).");
    }
    Ok(())
}

fn validate_new_provider(provider: &NewProvider) -> Result<(), &'static str> {
    if provider.name.trim().is_empty() {
        return Err("Enter a name for this provider.");
    }
    if provider.model.trim().is_empty() {
        return Err("Enter a model name.");
    }
    if provider.kind.is_hosted()
        && !(provider.kind == ProviderKind::Google && provider.google_oauth)
        && provider.api_key.as_deref().unwrap_or("").trim().is_empty()
    {
        return Err("An API key is required for this provider.");
    }
    if provider.google_oauth && provider.kind != ProviderKind::Google {
        return Err("Google OAuth can only be used with Google AI Studio.");
    }
    if provider.google_oauth
        && provider
            .base_url
            .as_deref()
            .is_some_and(|url| !url.trim().is_empty())
    {
        return Err("Google OAuth uses Google's secure Gemini endpoint; a custom endpoint cannot receive its access token.");
    }
    if let Some(base_url) = &provider.base_url {
        if !base_url.trim().is_empty() {
            let valid = Url::parse(base_url.trim())
                .map(|url| {
                    matches!(url.scheme(), "http" | "https")
                        && url.host_str().is_some()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.query().is_none()
                        && url.fragment().is_none()
                })
                .unwrap_or(false);
            if !valid {
                return Err(
                    "Enter an HTTP or HTTPS base URL without credentials or query parameters.",
                );
            }
        }
    }
    Ok(())
}

fn normalized_base_url(provider: &ProviderRecord) -> Result<Url, String> {
    let default = match provider.kind {
        ProviderKind::Openai => "https://api.openai.com/v1",
        ProviderKind::Anthropic => "https://api.anthropic.com/v1",
        ProviderKind::Google => "https://generativelanguage.googleapis.com/v1beta",
        ProviderKind::Ollama => DEFAULT_OLLAMA_URL,
    };
    let base = provider
        .base_url
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(default);
    let mut url =
        Url::parse(base.trim()).map_err(|_| "The provider base URL is invalid.".to_string())?;
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Ok(url)
}

fn endpoint(provider: &ProviderRecord, suffix: &str) -> Result<Url, String> {
    normalized_base_url(provider)?
        .join(suffix)
        .map_err(|_| "The provider endpoint is invalid.".to_string())
}

fn add_auth(
    request: reqwest::RequestBuilder,
    provider: &ProviderRecord,
    api_key: &str,
) -> reqwest::RequestBuilder {
    match provider.kind {
        ProviderKind::Openai => request.bearer_auth(api_key),
        ProviderKind::Anthropic => request
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01"),
        ProviderKind::Google => request.header("x-goog-api-key", api_key),
        ProviderKind::Ollama => request,
    }
}

fn provider_key(provider: &ProviderRecord) -> Result<String, String> {
    if !provider.kind.is_hosted() {
        return Ok(String::new());
    }
    credential_entry(&provider.id)?
        .get_password()
        .map_err(|_| "This provider's API key is missing. Remove and add it again.".to_string())
}

fn http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Could not initialize the network client.".to_string())
}

fn http_error(response: reqwest::Response) -> String {
    format!("Provider returned HTTP {}.", response.status().as_u16())
}

fn oauth_error(status: reqwest::StatusCode, body: &Value) -> String {
    let code = body["error"].as_str().unwrap_or("");
    match (status.as_u16(), code) {
        (_, "access_denied") => "Google sign-in was cancelled. Try again if you want to connect Gemini.".to_string(),
        (_, "invalid_client") => "Google rejected this OAuth client ID. Check that it is a Desktop app client ID.".to_string(),
        (_, "invalid_grant") => "Google authorization expired or was already used. Start sign-in again.".to_string(),
        (_, "invalid_scope") => "Google rejected the requested Gemini scopes. Check the OAuth consent-screen configuration.".to_string(),
        (_, "redirect_uri_mismatch") => "Google rejected the loopback redirect. Use an OAuth Desktop app client.".to_string(),
        (401, _) => "Google rejected the credential. Check the OAuth client and sign in again.".to_string(),
        (403, _) => "Google denied Gemini access. Check that Generative Language API is enabled and the account is a test user.".to_string(),
        (429, _) => "Google rate-limited the request. Wait a moment and try again.".to_string(),
        (400, _) => "Google rejected the OAuth request. Check the client ID, Cloud project ID, and consent-screen setup.".to_string(),
        _ => format!("Google OAuth request failed with HTTP {}.", status.as_u16()),
    }
}

fn google_api_error(status: reqwest::StatusCode, oauth: bool) -> String {
    match status.as_u16() {
        401 if oauth => "Google rejected the Gemini access token. Reconnect Google and try again.".to_string(),
        401 => "Google rejected the API key. Check that it is a valid Google AI Studio key.".to_string(),
        403 if oauth => "Google denied Gemini access. Check that Generative Language API is enabled and your account is a test user.".to_string(),
        403 => "Google denied Gemini access. Check that Generative Language API is enabled and the key or Cloud project is authorized.".to_string(),
        404 => "Google could not find this Gemini model. Check the model name and API version.".to_string(),
        429 => "Google rate-limited the request. Check the project's quota and try again later.".to_string(),
        400 if oauth => "Google rejected the Gemini request. Check the model name and configured Cloud project.".to_string(),
        _ => format!("Google AI Studio request failed with HTTP {}.", status.as_u16()),
    }
}

fn unix_time() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| "The system clock is incorrect. Check the date and time settings.".to_string())
}

fn pkce_pair() -> (String, String) {
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    let verifier = URL_SAFE_NO_PAD.encode(random);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn random_state() -> String {
    let mut random = [0u8; 32];
    OsRng.fill_bytes(&mut random);
    URL_SAFE_NO_PAD.encode(random)
}

fn google_authorization_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<Url, String> {
    let mut url = Url::parse(GOOGLE_OAUTH_AUTH_URL)
        .map_err(|_| "Could not prepare Google's sign-in page.".to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", GOOGLE_OAUTH_SCOPES)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent")
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state);
    Ok(url)
}

fn write_oauth_callback(stream: &mut TcpStream, success: bool) {
    let (status, body) = if success {
        (
            "200 OK",
            "Gemini is connected. You can close this browser tab and return to xBluegate.",
        )
    } else {
        (
            "400 Bad Request",
            "xBluegate could not verify this sign-in response. Return to the app and try again.",
        )
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

fn parse_oauth_callback_target(
    request: &str,
    expected_state: &str,
    expected_port: u16,
) -> Result<String, String> {
    let mut lines = request.lines();
    let request_target = lines
        .next()
        .and_then(|line| {
            let mut parts = line.split_whitespace();
            (parts.next() == Some("GET"))
                .then(|| parts.next())
                .flatten()
        })
        .ok_or_else(|| "Google returned an invalid sign-in response.".to_string())?;
    let expected_host = format!("127.0.0.1:{expected_port}");
    let valid_host = lines
        .find_map(|line| {
            line.split_once(':')
                .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        })
        .map(|(_, value)| value.trim() == expected_host)
        .unwrap_or(false);
    if !valid_host
        || !request_target.starts_with('/')
        || request_target.starts_with("//")
        || request_target.split('?').next() != Some("/")
    {
        return Err("Google returned an invalid sign-in response.".to_string());
    }
    let callback = Url::parse(&format!("http://127.0.0.1{request_target}"))
        .map_err(|_| "Google returned an invalid sign-in response.".to_string())?;
    let returned_state = callback
        .query_pairs()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.into_owned());
    if returned_state.as_deref() != Some(expected_state) {
        return Err(
            "Google sign-in could not be verified. For your security, try again.".to_string(),
        );
    }
    if let Some(error) = callback
        .query_pairs()
        .find(|(key, _)| key == "error")
        .map(|(_, value)| value.into_owned())
    {
        return Err(oauth_error(
            reqwest::StatusCode::BAD_REQUEST,
            &json!({"error": error}),
        ));
    }
    callback
        .query_pairs()
        .find(|(key, _)| key == "code")
        .map(|(_, value)| value.into_owned())
        .filter(|code| !code.is_empty())
        .ok_or_else(|| {
            "Google did not return an authorization code. Try signing in again.".to_string()
        })
}

fn receive_oauth_callback(
    listener: TcpListener,
    expected_state: &str,
    expected_port: u16,
) -> Result<String, String> {
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not prepare the secure Google sign-in callback.".to_string())?;
    let deadline = std::time::Instant::now() + OAUTH_CALLBACK_TIMEOUT;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .map_err(|_| "Could not read the Google sign-in response.".to_string())?;
                let mut request = Vec::with_capacity(1024);
                let mut buffer = [0u8; 1024];
                loop {
                    if request.len() >= 8192 {
                        write_oauth_callback(&mut stream, false);
                        return Err("The Google sign-in response was too large.".to_string());
                    }
                    match stream.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            request.extend_from_slice(&buffer[..count]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => {
                            write_oauth_callback(&mut stream, false);
                            return Err(
                                "Could not read the Google sign-in response. Try signing in again."
                                    .to_string(),
                            );
                        }
                    }
                }
                let request = String::from_utf8(request).map_err(|_| {
                    write_oauth_callback(&mut stream, false);
                    "The Google sign-in response was not valid text.".to_string()
                })?;
                match parse_oauth_callback_target(&request, expected_state, expected_port) {
                    Ok(code) => {
                        write_oauth_callback(&mut stream, true);
                        return Ok(code);
                    }
                    Err(error)
                        if error.starts_with("Google sign-in could not be verified.")
                            || error
                                .starts_with("Google returned an invalid sign-in response.") =>
                    {
                        write_oauth_callback(&mut stream, false);
                    }
                    Err(error) => {
                        write_oauth_callback(&mut stream, false);
                        return Err(error);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err(
                        "Google sign-in timed out. Reopen Manage models and try again.".to_string(),
                    );
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => {
                return Err("Could not receive the Google sign-in response. Try again.".to_string())
            }
        }
    }
}

async fn exchange_google_code(
    client: &Client,
    client_id: &str,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<GoogleOAuthTokens, String> {
    let form = [
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    let response = client
        .post("https://oauth2.googleapis.com/token")
        .form(&form)
        .send()
        .await
        .map_err(|_| {
            "Could not reach Google's token service. Check your internet connection.".to_string()
        })?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(oauth_error(status, &body));
    }
    let token: OAuthTokenResponse = serde_json::from_value(body)
        .map_err(|_| "Google returned an incomplete OAuth token response.".to_string())?;
    if token.access_token.is_empty() || token.expires_in == 0 {
        return Err("Google returned an incomplete OAuth token response.".to_string());
    }
    Ok(GoogleOAuthTokens {
        access_token: token.access_token,
        refresh_token: token.refresh_token,
        expires_at: unix_time()?.saturating_add(token.expires_in),
    })
}

fn read_google_tokens() -> Result<GoogleOAuthTokens, String> {
    let serialized = match google_oauth_entry()?.get_password() {
        Ok(serialized) => serialized,
        Err(keyring::Error::NoEntry) => {
            return Err(
                "Gemini is not signed in. Choose Sign in with Google in Manage models.".to_string(),
            )
        }
        Err(_) => {
            return Err(
                "Google sign-in data could not be read from the system keyring.".to_string(),
            )
        }
    };
    let tokens: GoogleOAuthTokens = serde_json::from_str(&serialized).map_err(|_| {
        "Saved Google sign-in data is invalid. Disconnect Google and sign in again.".to_string()
    })?;
    if !valid_google_tokens(&tokens) {
        return Err(
            "Saved Google sign-in data is incomplete. Sign in with Google again.".to_string(),
        );
    }
    Ok(tokens)
}

fn save_google_tokens(tokens: &GoogleOAuthTokens) -> Result<(), String> {
    let serialized = serde_json::to_string(tokens)
        .map_err(|_| "Google sign-in data could not be saved.".to_string())?;
    google_oauth_entry()?
        .set_password(&serialized)
        .map_err(|_| "Google sign-in data could not be saved to the system keyring.".to_string())
}

async fn google_access_token(config: &GoogleOAuthConfig) -> Result<String, String> {
    validate_google_oauth_config(config).map_err(str::to_string)?;
    let client_id = config.client_id.as_deref().unwrap_or("").trim();
    let mut tokens = read_google_tokens()?;
    if tokens.expires_at > unix_time()?.saturating_add(60) {
        return Ok(tokens.access_token);
    }
    let refresh_token = tokens
        .refresh_token
        .as_deref()
        .ok_or_else(|| "Google sign-in expired. Choose Sign in with Google again.".to_string())?;
    let response = http_client()?
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|_| {
            "Could not refresh Google sign-in. Check your connection and try again.".to_string()
        })?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(oauth_error(status, &body));
    }
    let refreshed: OAuthTokenResponse = serde_json::from_value(body)
        .map_err(|_| "Google returned an incomplete token refresh response.".to_string())?;
    if refreshed.access_token.is_empty() || refreshed.expires_in == 0 {
        return Err("Google returned an incomplete token refresh response.".to_string());
    }
    tokens.access_token = refreshed.access_token;
    if refreshed.refresh_token.is_some() {
        tokens.refresh_token = refreshed.refresh_token;
    }
    tokens.expires_at = unix_time()?.saturating_add(refreshed.expires_in);
    save_google_tokens(&tokens)?;
    Ok(tokens.access_token)
}

#[tauri::command]
fn save_google_oauth_config(app: AppHandle, setup: GoogleOAuthSetup) -> Result<AppState, String> {
    let config = GoogleOAuthConfig {
        client_id: Some(setup.client_id.trim().to_string()),
        project_id: Some(setup.project_id.trim().to_string()),
    };
    validate_google_oauth_config(&config).map_err(str::to_string)?;
    let tokens_exist = google_oauth_entry()
        .and_then(|entry| entry.get_password().map_err(|_| String::new()))
        .is_ok();
    if tokens_exist {
        return Err(
            "Disconnect Google before changing the OAuth client or Cloud project.".to_string(),
        );
    }
    let mut app_config = read_config(&app)?;
    app_config.google_oauth = config;
    write_config(&app, &app_config)?;
    Ok(public_state(app_config))
}

#[tauri::command]
async fn connect_google_oauth(app: AppHandle) -> Result<AppState, String> {
    let app_config = read_config(&app)?;
    validate_google_oauth_config(&app_config.google_oauth).map_err(str::to_string)?;
    let client_id = app_config
        .google_oauth
        .client_id
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_string();
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .map_err(|_| "Could not start the local Google sign-in callback. Check whether a security app is blocking local connections.".to_string())?;
    let port = listener
        .local_addr()
        .map_err(|_| "Could not prepare the Google sign-in callback.".to_string())?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}");
    let state = random_state();
    let (verifier, challenge) = pkce_pair();
    let authorization_url =
        google_authorization_url(&client_id, &redirect_uri, &state, &challenge)?;

    app.opener()
        .open_url(authorization_url.as_str(), None::<&str>)
        .map_err(|_| "Could not open your default browser. Choose a default browser in your system settings and try again.".to_string())?;

    let callback_state = state.clone();
    let callback = tauri::async_runtime::spawn_blocking(move || {
        receive_oauth_callback(listener, &callback_state, port)
    })
    .await
    .map_err(|_| "Google sign-in stopped unexpectedly. Try again.".to_string())??;
    let tokens = exchange_google_code(
        &http_client()?,
        &client_id,
        &callback,
        &redirect_uri,
        &verifier,
    )
    .await?;
    if tokens.refresh_token.as_deref().map_or(true, str::is_empty) {
        return Err("Google did not issue a refresh token. Disconnect any existing Gemini consent for this app in your Google Account, then sign in again.".to_string());
    }
    save_google_tokens(&tokens)?;
    Ok(public_state(app_config))
}

#[tauri::command]
async fn disconnect_google_oauth() -> Result<(), String> {
    let entry = google_oauth_entry()?;
    let serialized = match entry.get_password() {
        Ok(serialized) => serialized,
        Err(keyring::Error::NoEntry) => return Ok(()),
        Err(_) => {
            return Err(
                "Google sign-in data could not be read from the system keyring.".to_string(),
            )
        }
    };
    let tokens: GoogleOAuthTokens = match serde_json::from_str(&serialized) {
        Ok(tokens) => tokens,
        Err(_) => {
            entry
                .delete_credential()
                .map_err(|_| "Saved Google sign-in data is invalid and could not be removed from the system keyring.".to_string())?;
            return Err("Invalid local Google sign-in data was removed. Revoke xBluegate in your Google Account if it still appears there, then sign in again.".to_string());
        }
    };
    let token = tokens
        .refresh_token
        .as_deref()
        .unwrap_or(&tokens.access_token);
    let response = http_client()?
        .post("https://oauth2.googleapis.com/revoke")
        .form(&[("token", token)])
        .send()
        .await
        .map_err(|_| {
            "Could not reach Google to revoke access. Your sign-in remains saved; try again."
                .to_string()
        })?;
    if !response.status().is_success() {
        return Err(
            "Google could not revoke access. Your sign-in remains saved; try again.".to_string(),
        );
    }
    entry
        .delete_credential()
        .map_err(|_| "Google access was revoked, but local sign-in data could not be removed from the system keyring.".to_string())
}

#[tauri::command]
fn open_google_setup_page(app: AppHandle, page: String) -> Result<(), String> {
    let url = match page.as_str() {
        "clients" => "https://console.developers.google.com/auth/clients",
        "audience" => "https://console.developers.google.com/auth/audience",
        "api" => {
            "https://console.developers.google.com/apis/library/generativelanguage.googleapis.com"
        }
        "guide" => "https://aistudio.google.com/docs/oauth",
        _ => return Err("Unknown Google setup page.".to_string()),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|_| "Could not open the Google setup page in your default browser.".to_string())
}

#[tauri::command]
fn get_state(app: AppHandle) -> Result<AppState, String> {
    read_config(&app).map(public_state)
}

#[tauri::command]
fn add_provider(app: AppHandle, provider: NewProvider) -> Result<AppState, String> {
    validate_new_provider(&provider).map_err(str::to_string)?;
    let mut config = read_config(&app)?;
    if provider.google_oauth {
        validate_google_oauth_config(&config.google_oauth).map_err(str::to_string)?;
        read_google_tokens()?;
    }
    let id = uuid::Uuid::new_v4().to_string();
    if provider.kind.is_hosted() && !provider.google_oauth {
        let key = provider.api_key.as_deref().unwrap_or("").trim();
        credential_entry(&id)?
            .set_password(key)
            .map_err(|_| "The API key could not be saved to the system keyring.")?;
    }
    config.providers.push(ProviderRecord {
        id: id.clone(),
        name: provider.name.trim().to_string(),
        kind: provider.kind,
        model: provider.model.trim().to_string(),
        base_url: provider
            .base_url
            .map(|url| url.trim().trim_end_matches('/').to_string())
            .filter(|url| !url.is_empty()),
        google_oauth: provider.google_oauth,
    });
    if config.active_provider_id.is_none() {
        config.active_provider_id = Some(id.clone());
    }
    if let Err(error) = write_config(&app, &config) {
        if provider.kind.is_hosted() && !provider.google_oauth {
            if credential_entry(&id)
                .and_then(|entry| {
                    entry
                        .delete_credential()
                        .map_err(|_| "credential cleanup failed".to_string())
                })
                .is_err()
            {
                return Err(format!(
                    "{error} The newly saved key could not be removed from the system keyring."
                ));
            }
        }
        return Err(error);
    }
    Ok(public_state(config))
}

#[tauri::command]
fn remove_provider(app: AppHandle, provider_id: String) -> Result<AppState, String> {
    let mut config = read_config(&app)?;
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or("Provider not found.")?;
    let credential = if provider.kind.is_hosted() && !provider.google_oauth {
        Some(credential_entry(&provider_id)?)
    } else {
        None
    };
    let removes_credential = credential.is_some();
    if let Some(entry) = credential {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("The saved API key could not be deleted.".to_string()),
        }
    }
    let original_len = config.providers.len();
    config
        .providers
        .retain(|provider| provider.id != provider_id);
    if config.providers.len() == original_len {
        return Err("Provider not found.".to_string());
    }
    if config.active_provider_id.as_deref() == Some(provider_id.as_str()) {
        config.active_provider_id = config.providers.first().map(|provider| provider.id.clone());
    }
    write_config(&app, &config).map_err(|_| {
        if removes_credential {
            "The API key was deleted, but provider settings could not be saved. Try removing the provider again.".to_string()
        } else {
            "Provider settings could not be saved. Try removing the provider again.".to_string()
        }
    })?;
    Ok(public_state(config))
}

#[tauri::command]
fn set_active_provider(app: AppHandle, provider_id: String) -> Result<AppState, String> {
    let mut config = read_config(&app)?;
    if !config
        .providers
        .iter()
        .any(|provider| provider.id == provider_id)
    {
        return Err("Provider not found.".to_string());
    }
    config.active_provider_id = Some(provider_id);
    write_config(&app, &config)?;
    Ok(public_state(config))
}

async fn authenticated_request(
    app_config: &AppConfig,
    provider: &ProviderRecord,
    request: reqwest::RequestBuilder,
) -> Result<reqwest::RequestBuilder, String> {
    if provider.kind == ProviderKind::Google && provider.google_oauth {
        let token = google_access_token(&app_config.google_oauth).await?;
        let project_id = app_config
            .google_oauth
            .project_id
            .as_deref()
            .ok_or("Configure the Google Cloud project before signing in.")?;
        return Ok(request
            .bearer_auth(token)
            .header("x-goog-user-project", project_id));
    }
    if provider.kind.is_hosted() {
        let key = provider_key(provider)?;
        return Ok(add_auth(request, provider, &key));
    }
    Ok(request)
}

async fn request_connection(app: &AppHandle, provider_id: &str) -> Result<(), String> {
    let config = read_config(app)?;
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or("Provider not found.")?
        .clone();
    let path = match provider.kind {
        ProviderKind::Openai | ProviderKind::Anthropic | ProviderKind::Google => "models",
        ProviderKind::Ollama => "api/tags",
    };
    let request = authenticated_request(
        &config,
        &provider,
        http_client()?.get(endpoint(&provider, path)?),
    )
    .await?;
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check the URL and your connection.")?;
    if !response.status().is_success() {
        if provider.kind == ProviderKind::Google {
            return Err(google_api_error(response.status(), provider.google_oauth));
        }
        return Err(http_error(response));
    }
    Ok(())
}

#[tauri::command]
async fn test_provider(app: AppHandle, provider_id: String) -> Result<String, String> {
    request_connection(&app, &provider_id).await?;
    Ok("Connection verified.".to_string())
}

fn build_chat_payload(
    provider: &ProviderRecord,
    messages: &[ChatMessage],
) -> Result<(Url, Value), String> {
    let (path, body) = match provider.kind {
        ProviderKind::Openai => {
            let messages: Vec<Value> = messages
                .iter()
                .map(|message| json!({"role": message.role, "content": message.content}))
                .collect();
            (
                "chat/completions".to_string(),
                json!({"model": provider.model, "messages": messages}),
            )
        }
        ProviderKind::Anthropic => {
            let system = messages
                .iter()
                .filter(|message| message.role == "system")
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let messages: Vec<Value> = messages
                .iter()
                .filter(|message| message.role != "system")
                .map(|message| json!({"role": message.role, "content": message.content}))
                .collect();
            let mut body =
                json!({"model": provider.model, "max_tokens": 2048, "messages": messages});
            if !system.is_empty() {
                body["system"] = json!(system);
            }
            ("messages".to_string(), body)
        }
        ProviderKind::Google => {
            let system = messages
                .iter()
                .filter(|message| message.role == "system")
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let contents: Vec<Value> = messages
                .iter()
                .filter(|message| message.role != "system")
                .map(|message| {
                    let role = if message.role == "assistant" {
                        "model"
                    } else {
                        "user"
                    };
                    json!({"role": role, "parts": [{"text": message.content}]})
                })
                .collect();
            let mut body = json!({"contents": contents});
            if !system.is_empty() {
                body["systemInstruction"] = json!({"parts": [{"text": system}]});
            }
            (format!("models/{}:generateContent", provider.model), body)
        }
        ProviderKind::Ollama => {
            let messages: Vec<Value> = messages
                .iter()
                .map(|message| json!({"role": message.role, "content": message.content}))
                .collect();
            (
                "api/chat".to_string(),
                json!({"model": provider.model, "messages": messages, "stream": false}),
            )
        }
    };
    Ok((endpoint(provider, &path)?, body))
}

async fn chat_with_provider(
    app_config: &AppConfig,
    provider: &ProviderRecord,
    messages: &[ChatMessage],
) -> Result<String, String> {
    if messages.is_empty()
        || messages
            .iter()
            .any(|message| !matches!(message.role.as_str(), "system" | "user" | "assistant"))
    {
        return Err("The conversation contains an unsupported message.".to_string());
    }
    let (url, body) = build_chat_payload(provider, messages)?;
    let request =
        authenticated_request(app_config, provider, http_client()?.post(url).json(&body)).await?;
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check the URL and your connection.")?;
    if !response.status().is_success() {
        if provider.kind == ProviderKind::Google {
            return Err(google_api_error(response.status(), provider.google_oauth));
        }
        return Err(http_error(response));
    }
    let data: Value = response
        .json()
        .await
        .map_err(|_| "The provider returned an unreadable response.")?;
    let content = match provider.kind {
        ProviderKind::Openai => data["choices"][0]["message"]["content"].as_str(),
        ProviderKind::Anthropic => data["content"][0]["text"].as_str(),
        ProviderKind::Google => data["candidates"][0]["content"]["parts"][0]["text"].as_str(),
        ProviderKind::Ollama => data["message"]["content"].as_str(),
    };
    content
        .map(str::to_string)
        .ok_or_else(|| "The provider response did not contain a text reply.".to_string())
}

#[tauri::command]
async fn send_chat(
    app: AppHandle,
    provider_id: String,
    messages: Vec<ChatMessage>,
) -> Result<String, String> {
    let config = read_config(&app)?;
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or("Provider not found.")?
        .clone();
    chat_with_provider(&config, &provider, &messages).await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            system_metrics::run_system_monitor(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            add_provider,
            remove_provider,
            set_active_provider,
            test_provider,
            send_chat,
            save_google_oauth_config,
            connect_google_oauth,
            disconnect_google_oauth,
            open_google_setup_page
        ])
        .run(tauri::generate_context!())
        .expect("error while running xBluegate");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_provider(kind: ProviderKind) -> NewProvider {
        NewProvider {
            name: "Test".into(),
            model: kind.default_model().into(),
            kind,
            base_url: None,
            api_key: Some("example-key".into()),
            google_oauth: false,
        }
    }

    #[test]
    fn hosted_providers_require_an_api_key() {
        let mut provider = sample_provider(ProviderKind::Openai);
        provider.api_key = None;
        assert_eq!(
            validate_new_provider(&provider),
            Err("An API key is required for this provider.")
        );
    }

    #[test]
    fn oauth_provider_fields_match_the_frontend_contract() {
        let provider: NewProvider = serde_json::from_value(json!({
            "name": "Gemini",
            "kind": "google",
            "model": "gemini-2.0-flash",
            "baseUrl": null,
            "apiKey": null,
            "googleOAuth": true
        }))
        .unwrap();
        assert!(provider.google_oauth);

        let state = AppState {
            providers: vec![PublicProvider {
                id: "gemini-id".into(),
                name: "Gemini".into(),
                kind: ProviderKind::Google,
                model: "gemini-2.0-flash".into(),
                base_url: None,
                google_oauth: true,
            }],
            active_provider_id: None,
            google_oauth_configured: true,
            google_oauth_connected: true,
            google_oauth_storage_available: true,
            google_oauth_client_id: None,
            google_oauth_project_id: None,
        };
        let serialized = serde_json::to_value(state).unwrap();
        assert_eq!(serialized["googleOAuthConfigured"], true);
        assert_eq!(serialized["googleOAuthConnected"], true);
        assert_eq!(serialized["providers"][0]["googleOAuth"], true);
    }

    #[test]
    fn gemini_oauth_does_not_require_an_api_key() {
        let mut provider = sample_provider(ProviderKind::Google);
        provider.api_key = None;
        provider.google_oauth = true;
        assert_eq!(validate_new_provider(&provider), Ok(()));
    }

    #[test]
    fn incomplete_oauth_tokens_are_not_treated_as_connected() {
        let tokens = GoogleOAuthTokens {
            access_token: "access".into(),
            refresh_token: None,
            expires_at: 1,
        };
        assert!(!valid_google_tokens(&tokens));
    }

    #[test]
    fn oauth_is_only_available_for_google() {
        let mut provider = sample_provider(ProviderKind::Openai);
        provider.google_oauth = true;
        assert_eq!(
            validate_new_provider(&provider),
            Err("Google OAuth can only be used with Google AI Studio.")
        );
    }

    #[test]
    fn google_oauth_rejects_custom_endpoints() {
        let mut provider = sample_provider(ProviderKind::Google);
        provider.google_oauth = true;
        provider.base_url = Some("https://example.test/gemini".into());
        assert_eq!(
            validate_new_provider(&provider),
            Err("Google OAuth uses Google's secure Gemini endpoint; a custom endpoint cannot receive its access token.")
        );
    }

    #[test]
    fn local_ollama_does_not_require_an_api_key() {
        let mut provider = sample_provider(ProviderKind::Ollama);
        provider.api_key = None;
        assert_eq!(validate_new_provider(&provider), Ok(()));
    }

    #[test]
    fn rejects_non_http_provider_urls() {
        let mut provider = sample_provider(ProviderKind::Ollama);
        provider.base_url = Some("file:///private/config".into());
        assert_eq!(
            validate_new_provider(&provider),
            Err("Enter an HTTP or HTTPS base URL without credentials or query parameters.")
        );
    }

    #[test]
    fn rejects_credentials_embedded_in_provider_url() {
        let mut provider = sample_provider(ProviderKind::Openai);
        provider.base_url = Some("https://user:password@example.test/v1".into());
        assert_eq!(
            validate_new_provider(&provider),
            Err("Enter an HTTP or HTTPS base URL without credentials or query parameters.")
        );
    }

    #[test]
    fn provider_endpoint_keeps_version_prefix() {
        let provider = ProviderRecord {
            id: "local-test".into(),
            name: "Test".into(),
            kind: ProviderKind::Openai,
            model: "test-model".into(),
            base_url: Some("https://example.test/v1".into()),
            google_oauth: false,
        };
        assert_eq!(
            endpoint(&provider, "models").unwrap().as_str(),
            "https://example.test/v1/models"
        );
    }

    #[test]
    fn validates_desktop_oauth_client_and_cloud_project() {
        let config = GoogleOAuthConfig {
            client_id: Some("123456789012-example.apps.googleusercontent.com".into()),
            project_id: Some("gemini-test-123".into()),
        };
        assert_eq!(validate_google_oauth_config(&config), Ok(()));
    }

    #[test]
    fn rejects_oauth_web_client_and_invalid_project_id() {
        let config = GoogleOAuthConfig {
            client_id: Some("web-client-id".into()),
            project_id: Some("Gemini Test".into()),
        };
        assert_eq!(
            validate_google_oauth_config(&config),
            Err("Enter the OAuth client ID for a Google Cloud Desktop app.")
        );
    }

    #[test]
    fn rejects_invalid_google_cloud_project_id() {
        let config = GoogleOAuthConfig {
            client_id: Some("123456789012-example.apps.googleusercontent.com".into()),
            project_id: Some("Gemini Test".into()),
        };
        assert_eq!(
            validate_google_oauth_config(&config),
            Err("Enter a valid Google Cloud project ID (6-30 lowercase characters, starting with a letter).")
        );
    }

    #[test]
    fn pkce_uses_s256_and_a_valid_verifier() {
        let (verifier, challenge) = pkce_pair();
        assert!((43..=128).contains(&verifier.len()));
        assert!(verifier.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
        }));
        assert_eq!(
            challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
        );
    }

    #[test]
    fn authorization_url_uses_loopback_pkce_and_no_embedded_secret() {
        let url = google_authorization_url(
            "123456789012-example.apps.googleusercontent.com",
            "http://127.0.0.1:43129",
            "random-state",
            "pkce-challenge",
        )
        .unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.host_str(), Some("accounts.google.com"));
        assert_eq!(
            query.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:43129")
        );
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(query.get("state").map(String::as_str), Some("random-state"));
        assert!(query
            .get("scope")
            .is_some_and(|scope| scope.contains("generative-language.retriever")));
        assert!(!query.contains_key("client_secret"));
    }

    #[test]
    fn loopback_callback_requires_matching_state() {
        let request =
            "GET /?code=one-time-code&state=expected HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n\r\n";
        assert_eq!(
            parse_oauth_callback_target(request, "expected", 1234),
            Ok("one-time-code".into())
        );
        assert!(parse_oauth_callback_target(request, "attacker-controlled", 1234).is_err());
        assert!(parse_oauth_callback_target(request, "expected", 5678).is_err());
    }

    #[test]
    fn oauth_callback_requires_the_exact_loopback_route_and_host() {
        let wrong_route = "GET /elsewhere?code=one-time-code&state=expected HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n\r\n";
        let wrong_host =
            "GET /?code=one-time-code&state=expected HTTP/1.1\r\nHost: localhost:1234\r\n\r\n";
        assert!(parse_oauth_callback_target(wrong_route, "expected", 1234).is_err());
        assert!(parse_oauth_callback_target(wrong_host, "expected", 1234).is_err());
    }

    #[test]
    fn loopback_callback_surfaces_google_denial() {
        let request =
            "GET /?error=access_denied&state=expected HTTP/1.1\r\nHost: 127.0.0.1:1234\r\n\r\n";
        assert_eq!(
            parse_oauth_callback_target(request, "expected", 1234),
            Err("Google sign-in was cancelled. Try again if you want to connect Gemini.".into())
        );
    }
}
