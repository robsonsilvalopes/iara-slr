//! `settings.json` no diretório de configuração do usuário.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
/// Quantos projetos recentes a tela inicial lembra.
pub const MAX_RECENT: usize = 12;
const FILE: &str = "settings.json";

/// Quem usa esta instalação. O `uuid` identifica o revisor em todos os projetos
/// e não muda quando o nome muda.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewerProfile {
    pub uuid: String,
    pub name: String,
    pub initials: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentProject {
    pub path: PathBuf,
    pub name: String,
    pub last_opened: String,
}

/// Conta da web conectada a um servidor (o token fica no cofre do sistema).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerAccount {
    pub user_uuid: String,
    pub name: String,
    pub connected_at: String,
}

/// Um servidor da versão web (Configurações → Servidor web).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub id: String,
    pub name: String,
    /// Sem barra no fim.
    pub url: String,
    pub account: Option<ServerAccount>,
}

/// Padrões para novos vínculos de projeto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncDefaults {
    /// `manual`, `auto` ou `paused`.
    pub mode: String,
    pub interval_minutes: i64,
    pub sync_pdfs: bool,
    pub omit_ai_io: bool,
}

impl Default for SyncDefaults {
    fn default() -> Self {
        Self {
            mode: "manual".into(),
            interval_minutes: 15,
            sync_pdfs: true,
            omit_ai_io: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub reviewer: ReviewerProfile,
    pub ollama_url: String,
    /// Usado pelo Unpaywall e pelo Crossref (Fase 5).
    pub contact_email: Option<String>,
    /// `None` segue o idioma do sistema.
    pub language: Option<String>,
    pub recent_projects: Vec<RecentProject>,
    /// Uuid desta instalação (`ALR-Client-Id` da sincronização), gerado uma vez.
    pub installation_id: Option<String>,
    pub servers: Vec<ServerConfig>,
    pub sync_defaults: SyncDefaults,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reviewer: ReviewerProfile {
                uuid: uuid::Uuid::now_v7().to_string(),
                name: system_user_name(),
                initials: None,
            },
            ollama_url: DEFAULT_OLLAMA_URL.into(),
            contact_email: None,
            language: None,
            recent_projects: Vec::new(),
            installation_id: Some(uuid::Uuid::now_v7().to_string()),
            servers: Vec::new(),
            sync_defaults: SyncDefaults::default(),
        }
    }
}

/// Alteração vinda da tela Configurações (o `uuid` do revisor nunca muda por aqui).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsUpdate {
    pub reviewer_name: String,
    pub reviewer_initials: Option<String>,
    pub ollama_url: String,
    pub contact_email: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("o nome do revisor é obrigatório")]
    ReviewerNameRequired,
    #[error("as iniciais devem ter no máximo 5 caracteres")]
    InitialsTooLong,
    #[error("endereço do Ollama inválido: use http:// ou https://")]
    InvalidOllamaUrl,
    #[error("e-mail de contato inválido")]
    InvalidEmail,
    #[error("idioma não suportado: {0}")]
    UnsupportedLanguage(String),
    #[error("endereço do servidor inválido: use https:// (http:// só em localhost)")]
    InvalidServerUrl,
    #[error("o nome do servidor é obrigatório")]
    ServerNameRequired,
    #[error("este servidor já está na lista")]
    ServerExists,
    #[error("servidor não encontrado")]
    ServerNotFound,
    #[error("erro ao ler ou gravar as configurações: {0}")]
    Io(#[from] std::io::Error),
}

pub const LANGUAGES: &[&str] = &["pt-BR", "en"];

impl SettingsUpdate {
    fn validated(self) -> Result<Self, ConfigError> {
        let reviewer_name = self.reviewer_name.trim().to_string();
        if reviewer_name.is_empty() {
            return Err(ConfigError::ReviewerNameRequired);
        }
        let reviewer_initials = blank_to_none(self.reviewer_initials);
        if reviewer_initials
            .as_ref()
            .is_some_and(|i| i.chars().count() > 5)
        {
            return Err(ConfigError::InitialsTooLong);
        }

        let ollama_url = self.ollama_url.trim().trim_end_matches('/').to_string();
        let ollama_url = if ollama_url.is_empty() {
            DEFAULT_OLLAMA_URL.to_string()
        } else {
            match url::Url::parse(&ollama_url) {
                Ok(u) if matches!(u.scheme(), "http" | "https") && u.host().is_some() => ollama_url,
                _ => return Err(ConfigError::InvalidOllamaUrl),
            }
        };

        let contact_email = blank_to_none(self.contact_email);
        if let Some(email) = &contact_email {
            if !looks_like_email(email) {
                return Err(ConfigError::InvalidEmail);
            }
        }

        let language = blank_to_none(self.language);
        if let Some(lang) = &language {
            if !LANGUAGES.contains(&lang.as_str()) {
                return Err(ConfigError::UnsupportedLanguage(lang.clone()));
            }
        }

        Ok(Self {
            reviewer_name,
            reviewer_initials,
            ollama_url,
            contact_email,
            language,
        })
    }
}

/// Lê e grava o `settings.json`.
#[derive(Debug)]
pub struct ConfigStore {
    dir: PathBuf,
    settings: Settings,
}

impl ConfigStore {
    /// Carrega de `dir`. Arquivo ausente: padrões (e grava, para fixar o uuid do revisor).
    /// Arquivo ilegível: guarda uma cópia `.bak` e recomeça dos padrões.
    pub fn load(dir: &Path) -> Result<Self, ConfigError> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let (settings, write_back) = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(s) => (s, false),
                Err(e) => {
                    tracing::warn!(error = %e, "settings.json ilegível; usando padrões");
                    fs::copy(&path, dir.join(format!("{FILE}.bak")))?;
                    (Settings::default(), true)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), true),
            Err(e) => return Err(e.into()),
        };
        let mut settings = settings;
        let write_back = write_back || settings.installation_id.is_none();
        if settings.installation_id.is_none() {
            settings.installation_id = Some(uuid::Uuid::now_v7().to_string());
        }
        let store = Self {
            dir: dir.to_path_buf(),
            settings,
        };
        if write_back {
            store.save()?;
        }
        Ok(store)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn update(&mut self, update: SettingsUpdate) -> Result<&Settings, ConfigError> {
        let u = update.validated()?;
        let mut next = self.settings.clone();
        next.reviewer.name = u.reviewer_name;
        next.reviewer.initials = u.reviewer_initials;
        next.ollama_url = u.ollama_url;
        next.contact_email = u.contact_email;
        next.language = u.language;
        self.replace(next)
    }

    /// Põe o projeto no topo da lista de recentes.
    pub fn touch_recent(&mut self, path: &Path, name: &str) -> Result<&Settings, ConfigError> {
        let mut next = self.settings.clone();
        next.recent_projects.retain(|r| !same_path(&r.path, path));
        next.recent_projects.insert(
            0,
            RecentProject {
                path: path.to_path_buf(),
                name: name.to_string(),
                last_opened: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            },
        );
        next.recent_projects.truncate(MAX_RECENT);
        self.replace(next)
    }

    pub fn installation_id(&self) -> String {
        self.settings.installation_id.clone().unwrap_or_default()
    }

    pub fn add_server(&mut self, name: &str, url: &str) -> Result<&Settings, ConfigError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(ConfigError::ServerNameRequired);
        }
        let url = normalize_server_url(url).ok_or(ConfigError::InvalidServerUrl)?;
        if self.settings.servers.iter().any(|s| s.url == url) {
            return Err(ConfigError::ServerExists);
        }
        let mut next = self.settings.clone();
        next.servers.push(ServerConfig {
            id: uuid::Uuid::now_v7().to_string(),
            name: name.to_string(),
            url,
            account: None,
        });
        self.replace(next)
    }

    pub fn remove_server(&mut self, id: &str) -> Result<&Settings, ConfigError> {
        let mut next = self.settings.clone();
        let before = next.servers.len();
        next.servers.retain(|s| s.id != id);
        if next.servers.len() == before {
            return Err(ConfigError::ServerNotFound);
        }
        self.replace(next)
    }

    pub fn set_server_account(
        &mut self,
        id: &str,
        account: Option<ServerAccount>,
    ) -> Result<&Settings, ConfigError> {
        let mut next = self.settings.clone();
        let server = next
            .servers
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or(ConfigError::ServerNotFound)?;
        server.account = account;
        self.replace(next)
    }

    pub fn server(&self, id: &str) -> Option<&ServerConfig> {
        self.settings.servers.iter().find(|s| s.id == id)
    }

    pub fn server_by_url(&self, url: &str) -> Option<&ServerConfig> {
        let url = normalize_server_url(url)?;
        self.settings.servers.iter().find(|s| s.url == url)
    }

    pub fn set_sync_defaults(&mut self, defaults: SyncDefaults) -> Result<&Settings, ConfigError> {
        let mut next = self.settings.clone();
        next.sync_defaults = SyncDefaults {
            mode: match defaults.mode.as_str() {
                "auto" | "paused" => defaults.mode,
                _ => "manual".into(),
            },
            interval_minutes: defaults.interval_minutes.clamp(1, 1440),
            ..defaults
        };
        self.replace(next)
    }

    pub fn forget_recent(&mut self, path: &Path) -> Result<&Settings, ConfigError> {
        let mut next = self.settings.clone();
        next.recent_projects.retain(|r| !same_path(&r.path, path));
        self.replace(next)
    }

    fn replace(&mut self, next: Settings) -> Result<&Settings, ConfigError> {
        let previous = std::mem::replace(&mut self.settings, next);
        if let Err(e) = self.save() {
            self.settings = previous;
            return Err(e);
        }
        Ok(&self.settings)
    }

    fn save(&self) -> Result<(), ConfigError> {
        crate::files::write_json_atomic(&self.dir.join(FILE), &self.settings)?;
        Ok(())
    }
}

/// No Windows, caminhos diferem só em maiúsculas/minúsculas e barras.
fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
        norm(a) == norm(b)
    } else {
        a == b
    }
}

/// Endereço de servidor sem barra no fim; HTTPS obrigatório, exceto em localhost.
fn normalize_server_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches('/');
    let parsed = url::Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?;
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    match parsed.scheme() {
        "https" => Some(trimmed.to_string()),
        "http" if local => Some(trimmed.to_string()),
        _ => None,
    }
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn looks_like_email(email: &str) -> bool {
    let mut parts = email.split('@');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(local), Some(domain), None) => {
            !local.is_empty()
                && !email.contains(char::is_whitespace)
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        }
        _ => false,
    }
}

fn system_user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Revisor".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update() -> SettingsUpdate {
        SettingsUpdate {
            reviewer_name: " Ana ".into(),
            reviewer_initials: Some(" AS ".into()),
            ollama_url: "http://192.168.0.10:11434/".into(),
            contact_email: Some("ana@example.org".into()),
            language: Some("pt-BR".into()),
        }
    }

    #[test]
    fn first_load_creates_file_with_stable_reviewer_uuid() {
        let dir = tempfile::tempdir().expect("tempdir");
        let first = ConfigStore::load(dir.path()).expect("carrega");
        assert!(dir.path().join(FILE).is_file());
        let again = ConfigStore::load(dir.path()).expect("carrega de novo");
        assert_eq!(
            first.settings().reviewer.uuid,
            again.settings().reviewer.uuid
        );
        assert_eq!(again.settings().ollama_url, DEFAULT_OLLAMA_URL);
    }

    #[test]
    fn update_normalizes_and_persists() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ConfigStore::load(dir.path()).expect("carrega");
        let uuid = store.settings().reviewer.uuid.clone();
        store.update(update()).expect("salva");

        let reloaded = ConfigStore::load(dir.path()).expect("recarrega");
        let s = reloaded.settings();
        assert_eq!(s.reviewer.uuid, uuid);
        assert_eq!(s.reviewer.name, "Ana");
        assert_eq!(s.reviewer.initials.as_deref(), Some("AS"));
        assert_eq!(s.ollama_url, "http://192.168.0.10:11434");
        assert_eq!(s.language.as_deref(), Some("pt-BR"));
    }

    #[test]
    fn empty_ollama_url_falls_back_to_default() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ConfigStore::load(dir.path()).expect("carrega");
        store
            .update(SettingsUpdate {
                ollama_url: "  ".into(),
                ..update()
            })
            .expect("salva");
        assert_eq!(store.settings().ollama_url, DEFAULT_OLLAMA_URL);
    }

    #[test]
    fn rejects_invalid_values_without_changing_anything() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ConfigStore::load(dir.path()).expect("carrega");
        let before = store.settings().clone();
        let cases = [
            SettingsUpdate {
                reviewer_name: " ".into(),
                ..update()
            },
            SettingsUpdate {
                reviewer_initials: Some("ABCDEF".into()),
                ..update()
            },
            SettingsUpdate {
                ollama_url: "localhost:11434".into(),
                ..update()
            },
            SettingsUpdate {
                ollama_url: "ftp://host".into(),
                ..update()
            },
            SettingsUpdate {
                contact_email: Some("ana@".into()),
                ..update()
            },
            SettingsUpdate {
                contact_email: Some("a b@x.org".into()),
                ..update()
            },
            SettingsUpdate {
                language: Some("fr".into()),
                ..update()
            },
        ];
        for case in cases {
            assert!(store.update(case.clone()).is_err(), "aceitou {case:?}");
        }
        assert_eq!(store.settings(), &before);
    }

    #[test]
    fn recent_projects_move_to_top_without_duplicates() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ConfigStore::load(dir.path()).expect("carrega");
        store
            .touch_recent(Path::new("/p/a.alrproj"), "A")
            .expect("a");
        store
            .touch_recent(Path::new("/p/b.alrproj"), "B")
            .expect("b");
        store
            .touch_recent(Path::new("/p/a.alrproj"), "A2")
            .expect("a de novo");
        let names: Vec<_> = store
            .settings()
            .recent_projects
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(names, vec!["A2", "B"]);

        for i in 0..20 {
            store
                .touch_recent(&PathBuf::from(format!("/p/{i}.alrproj")), "x")
                .expect("x");
        }
        assert_eq!(store.settings().recent_projects.len(), MAX_RECENT);

        store
            .forget_recent(Path::new("/p/19.alrproj"))
            .expect("esquece");
        assert_eq!(store.settings().recent_projects.len(), MAX_RECENT - 1);
    }

    #[test]
    fn unreadable_file_is_backed_up_and_reset() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join(FILE), "{ quebrado").expect("escreve");
        let store = ConfigStore::load(dir.path()).expect("carrega");
        assert_eq!(store.settings().ollama_url, DEFAULT_OLLAMA_URL);
        assert!(dir.path().join("settings.json.bak").is_file());
    }

    #[test]
    fn servers_and_installation_id() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ConfigStore::load(dir.path()).expect("carrega");
        let id = store.installation_id();
        assert_eq!(id.len(), 36);
        assert!(store.add_server("Web", "http://example.org").is_err());
        store
            .add_server("Local", "http://localhost:8081/")
            .expect("adiciona");
        assert!(matches!(
            store.add_server("De novo", "http://localhost:8081"),
            Err(ConfigError::ServerExists)
        ));
        let server = store
            .server_by_url("http://localhost:8081/")
            .expect("acha")
            .clone();
        assert_eq!(server.url, "http://localhost:8081");
        let reloaded = ConfigStore::load(dir.path()).expect("recarrega");
        assert_eq!(reloaded.installation_id(), id);
        assert_eq!(reloaded.settings().servers.len(), 1);
        store.remove_server(&server.id).expect("remove");
        assert!(store.settings().servers.is_empty());
    }

    #[test]
    fn missing_fields_take_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(
            dir.path().join(FILE),
            r#"{"reviewer":{"uuid":"u1","name":"Ana","initials":null}}"#,
        )
        .expect("escreve");
        let store = ConfigStore::load(dir.path()).expect("carrega");
        assert_eq!(store.settings().reviewer.uuid, "u1");
        assert_eq!(store.settings().ollama_url, DEFAULT_OLLAMA_URL);
    }
}
