#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use keyring::Entry;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, time::Duration};
use tauri::{AppHandle, Manager};

const KEYRING_SERVICE: &str = "com.bluegate.desktop";
const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewProvider {
    name: String,
    kind: ProviderKind,
    model: String,
    base_url: Option<String>,
    api_key: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicProvider {
    id: String,
    name: String,
    kind: ProviderKind,
    model: String,
    base_url: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct AppConfig {
    providers: Vec<ProviderRecord>,
    active_provider_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppState {
    providers: Vec<PublicProvider>,
    active_provider_id: Option<String>,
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
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "Provider settings could not be read.".to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(_) => Err("Provider settings could not be read.".to_string()),
    }
}

fn write_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(config).map_err(|_| "Provider settings could not be saved.".to_string())?;
    fs::write(config_path(app)?, bytes).map_err(|_| "Provider settings could not be saved.".to_string())
}

fn credential_entry(provider_id: &str) -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, provider_id).map_err(|_| "Windows credential storage is unavailable.".to_string())
}

fn public_state(config: AppConfig) -> AppState {
    let providers = config
        .providers
        .into_iter()
        .map(|provider| {
            PublicProvider {
                id: provider.id,
                name: provider.name,
                kind: provider.kind,
                model: provider.model,
                base_url: provider.base_url,
            }
        })
        .collect();
    AppState {
        providers,
        active_provider_id: config.active_provider_id,
    }
}

fn validate_new_provider(provider: &NewProvider) -> Result<(), &'static str> {
    if provider.name.trim().is_empty() {
        return Err("Enter a name for this provider.");
    }
    if provider.model.trim().is_empty() {
        return Err("Enter a model name.");
    }
    if provider.kind.is_hosted() && provider.api_key.as_deref().unwrap_or("").trim().is_empty() {
        return Err("An API key is required for this provider.");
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
                return Err("Enter an HTTP or HTTPS base URL without credentials or query parameters.");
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
    let mut url = Url::parse(base.trim()).map_err(|_| "The provider base URL is invalid.".to_string())?;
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

fn add_auth(request: reqwest::RequestBuilder, provider: &ProviderRecord, api_key: &str) -> reqwest::RequestBuilder {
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

#[tauri::command]
fn get_state(app: AppHandle) -> Result<AppState, String> {
    read_config(&app).map(public_state)
}

#[tauri::command]
fn add_provider(app: AppHandle, provider: NewProvider) -> Result<AppState, String> {
    validate_new_provider(&provider).map_err(str::to_string)?;
    let mut config = read_config(&app)?;
    let id = uuid::Uuid::new_v4().to_string();
    if provider.kind.is_hosted() {
        let key = provider.api_key.as_deref().unwrap_or("").trim();
        credential_entry(&id)?
            .set_password(key)
            .map_err(|_| "The API key could not be saved to Windows Credential Manager.")?;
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
    });
    if config.active_provider_id.is_none() {
        config.active_provider_id = Some(id.clone());
    }
    if let Err(error) = write_config(&app, &config) {
        if provider.kind.is_hosted() {
            if credential_entry(&id).and_then(|entry| {
                entry
                    .delete_credential()
                    .map_err(|_| "credential cleanup failed".to_string())
            }).is_err() {
                return Err(format!("{error} The newly saved key could not be removed from Windows Credential Manager."));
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
    let credential = if provider.kind.is_hosted() {
        Some(credential_entry(&provider_id)?)
    } else {
        None
    };
    if let Some(entry) = credential {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("The saved API key could not be deleted.".to_string()),
        }
    }
    let original_len = config.providers.len();
    config.providers.retain(|provider| provider.id != provider_id);
    if config.providers.len() == original_len {
        return Err("Provider not found.".to_string());
    }
    if config.active_provider_id.as_deref() == Some(provider_id.as_str()) {
        config.active_provider_id = config.providers.first().map(|provider| provider.id.clone());
    }
    write_config(&app, &config).map_err(|_| {
        "The API key was deleted, but provider settings could not be saved. Try removing the provider again.".to_string()
    })?;
    Ok(public_state(config))
}

#[tauri::command]
fn set_active_provider(app: AppHandle, provider_id: String) -> Result<AppState, String> {
    let mut config = read_config(&app)?;
    if !config.providers.iter().any(|provider| provider.id == provider_id) {
        return Err("Provider not found.".to_string());
    }
    config.active_provider_id = Some(provider_id);
    write_config(&app, &config)?;
    Ok(public_state(config))
}

async fn request_connection(app: &AppHandle, provider_id: &str) -> Result<(), String> {
    let config = read_config(app)?;
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or("Provider not found.")?;
    let key = provider_key(provider)?;
    let path = match provider.kind {
        ProviderKind::Openai | ProviderKind::Anthropic | ProviderKind::Google => "models",
        ProviderKind::Ollama => "api/tags",
    };
    let response = add_auth(http_client()?.get(endpoint(provider, path)?), provider, &key)
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check the URL and your connection.")?;
    if !response.status().is_success() {
        return Err(http_error(response));
    }
    Ok(())
}

#[tauri::command]
async fn test_provider(app: AppHandle, provider_id: String) -> Result<String, String> {
    request_connection(&app, &provider_id).await?;
    Ok("Connection verified.".to_string())
}

fn build_chat_payload(provider: &ProviderRecord, messages: &[ChatMessage]) -> Result<(Url, Value), String> {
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
            let mut body = json!({"model": provider.model, "max_tokens": 2048, "messages": messages});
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
                    let role = if message.role == "assistant" { "model" } else { "user" };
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

async fn chat_with_provider(provider: &ProviderRecord, api_key: &str, messages: &[ChatMessage]) -> Result<String, String> {
    if messages.is_empty() || messages.iter().any(|message| !matches!(message.role.as_str(), "system" | "user" | "assistant")) {
        return Err("The conversation contains an unsupported message.".to_string());
    }
    let (url, body) = build_chat_payload(provider, messages)?;
    let mut request = http_client()?.post(url).json(&body);
    if provider.kind.is_hosted() {
        request = add_auth(request, provider, api_key);
    }
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check the URL and your connection.")?;
    if !response.status().is_success() {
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
async fn send_chat(app: AppHandle, provider_id: String, messages: Vec<ChatMessage>) -> Result<String, String> {
    let config = read_config(&app)?;
    let provider = config
        .providers
        .iter()
        .find(|provider| provider.id == provider_id)
        .ok_or("Provider not found.")?;
    let key = provider_key(provider)?;
    chat_with_provider(provider, &key, &messages).await
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_state,
            add_provider,
            remove_provider,
            set_active_provider,
            test_provider,
            send_chat
        ])
        .run(tauri::generate_context!())
        .expect("error while running Bluegate");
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
        }
    }

    #[test]
    fn hosted_providers_require_an_api_key() {
        let mut provider = sample_provider(ProviderKind::Openai);
        provider.api_key = None;
        assert_eq!(validate_new_provider(&provider), Err("An API key is required for this provider."));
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
        };
        assert_eq!(endpoint(&provider, "models").unwrap().as_str(), "https://example.test/v1/models");
    }
}
