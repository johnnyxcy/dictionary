use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::model::{ServiceTier, Setup};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelOption {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub efforts: Vec<String>,
    pub default_effort: String,
    pub is_default: bool,
    #[serde(default)]
    pub supports_fast: bool,
}

impl ModelOption {
    pub fn supports(&self, effort: &str) -> bool {
        !effort.is_empty() && self.efforts.iter().any(|value| value == effort)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillSource {
    pub path: PathBuf,
    pub name: String,
    pub hash: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub executable: PathBuf,
    pub cli_version: String,
    pub retrieved_at: String,
    pub configured_model: Option<String>,
    pub models: Vec<ModelOption>,
    pub skills: Vec<SkillSource>,
    #[serde(default)]
    pub skill_diagnostic: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[default]
    OpenAi,
    DeepSeek,
    Custom,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::DeepSeek => "DeepSeek",
            Self::Custom => "Custom",
        }
    }

    pub fn defaults(self) -> ApiProfile {
        let (endpoint, model) = match self {
            Self::OpenAi => ("https://api.openai.com/v1/chat/completions", "gpt-4.1-mini"),
            Self::DeepSeek => (
                "https://api.deepseek.com/chat/completions",
                "deepseek-flash",
            ),
            Self::Custom => ("", ""),
        };
        ApiProfile {
            endpoint: endpoint.into(),
            model: model.into(),
            key: ApiKey::default(),
            efforts: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApiKey(pub String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiProfile {
    pub endpoint: String,
    pub model: String,
    pub key: ApiKey,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub efforts: BTreeMap<String, String>,
}

impl ApiProfile {
    pub fn effort(&self) -> &str {
        self.efforts
            .get(&self.model)
            .map(String::as_str)
            .unwrap_or(crate::api_models::PROVIDER_DEFAULT)
    }

    pub fn set_effort(&mut self, effort: &str) {
        if effort == crate::api_models::PROVIDER_DEFAULT {
            self.efforts.remove(&self.model);
        } else {
            self.efforts.insert(self.model.clone(), effort.to_owned());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiSettings {
    pub enabled: bool,
    pub provider: Provider,
    pub profiles: BTreeMap<Provider, ApiProfile>,
}

impl ApiSettings {
    pub fn profile(&self) -> ApiProfile {
        self.profiles
            .get(&self.provider)
            .cloned()
            .unwrap_or_else(|| self.provider.defaults())
    }

    pub fn profile_mut(&mut self) -> &mut ApiProfile {
        self.profiles
            .entry(self.provider)
            .or_insert_with(|| self.provider.defaults())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    // Preferences saved before API support always represented a CLI connection.
    #[serde(default)]
    pub api: ApiSettings,
    pub version: u32,
    pub model: String,
    pub effort: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cli_efforts: BTreeMap<String, String>,
    #[serde(default)]
    pub fast_mode: bool,
    pub skill_path: PathBuf,
    #[serde(default)]
    pub cli_path: Option<PathBuf>,
    #[serde(default)]
    pub appearance: Appearance,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            api: ApiSettings {
                enabled: true,
                ..Default::default()
            },
            model: String::new(),
            effort: String::new(),
            cli_efforts: BTreeMap::new(),
            fast_mode: false,
            skill_path: std::env::var_os("DICTIONARY_SKILL_PATH")
                .map(PathBuf::from)
                .unwrap_or_default(),
            cli_path: None,
            appearance: Appearance::System,
        }
    }
}

impl Preferences {
    pub fn initial(catalog: &Catalog) -> Self {
        let model = catalog
            .models
            .iter()
            .find(|m| {
                catalog
                    .configured_model
                    .as_ref()
                    .is_some_and(|name| &m.model == name || &m.id == name)
            })
            .or_else(|| catalog.models.iter().find(|m| m.is_default))
            .or_else(|| catalog.models.first());
        Self {
            api: ApiSettings::default(),
            version: 1,
            cli_efforts: BTreeMap::new(),
            fast_mode: false,
            cli_path: Some(catalog.executable.clone()),
            appearance: Appearance::System,
            model: model.map(|m| m.model.clone()).unwrap_or_default(),
            effort: model
                .map(|m| {
                    if m.supports("low") {
                        "low".into()
                    } else if m.supports(&m.default_effort) {
                        m.default_effort.clone()
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default(),
            // Differing sources require an explicit choice, never an arbitrary copy.
            skill_path: if catalog.skills.len() == 1 {
                catalog.skills[0].path.clone()
            } else {
                PathBuf::new()
            },
        }
    }

    pub fn select_cli_model(&mut self, model: &ModelOption) {
        if self.model == model.model {
            return;
        }
        if !self.model.is_empty() && !self.effort.is_empty() {
            self.cli_efforts
                .insert(self.model.clone(), self.effort.clone());
        }
        self.model = model.model.clone();
        if let Some(saved) = self
            .cli_efforts
            .get(&self.model)
            .filter(|value| model.supports(value))
        {
            self.effort = saved.clone();
        } else if !model.supports(&self.effort) {
            self.effort.clear();
        }
    }

    pub fn setup<'a>(&self, catalog: impl Into<Option<&'a Catalog>>) -> Result<Setup> {
        ensure!(
            self.version == 1,
            "Settings were created by a newer JDict version"
        );
        if self.api.enabled {
            let profile = self.api.profile();
            let endpoint = reqwest::Url::parse(&profile.endpoint)
                .context("Enter a full chat completions endpoint URL")?;
            ensure!(
                matches!(endpoint.scheme(), "http" | "https")
                    && endpoint.has_host()
                    && endpoint.username().is_empty()
                    && endpoint.password().is_none()
                    && endpoint.query().is_none()
                    && endpoint.fragment().is_none(),
                "Use an HTTP(S) endpoint without credentials, query, or fragment"
            );
            ensure!(
                !profile.model.trim().is_empty(),
                "Enter an API model in Settings"
            );
            ensure!(
                !profile.key.0.trim().is_empty(),
                "Enter an API key in Settings"
            );
            ensure!(
                !self.skill_path.as_os_str().is_empty(),
                "Choose your dictionary SKILL.md in Settings"
            );
            let effort = profile.effort().to_owned();
            self.api
                .provider
                .thinking(&profile.model)
                .validate(&effort)?;
            return Ok(Setup {
                api_provider: Some(self.api.provider),
                api_endpoint: Some(endpoint.to_string()),
                executable: PathBuf::new(),
                cli_version: String::new(),
                model: profile.model,
                effort,
                service_tier: None,
                skill_path: self.skill_path.clone(),
                skill_name: "dict".into(),
            });
        }
        let catalog = catalog
            .into()
            .context("Refresh the model catalog in Settings")?;
        // A catalog from another executable cannot validate this connection.
        // Development overrides intentionally take precedence over saved paths.
        let executable = std::env::var_os("DICTIONARY_CLI")
            .map(PathBuf::from)
            .or_else(|| self.cli_path.clone());
        ensure!(
            executable
                .as_ref()
                .is_none_or(|path| path == &catalog.executable),
            "Connect to the selected CLI before choosing a model. Refresh Settings to try again."
        );
        let model = catalog
            .models
            .iter()
            .find(|m| m.model == self.model)
            .context("Choose an available model in Settings")?;
        ensure!(
            model.supports(&self.effort),
            "Choose a supported thinking effort in Settings. Max requires literal max support."
        );
        ensure!(
            !self.fast_mode || model.supports_fast,
            "Fast mode is unavailable for this model. Turn it off or choose a supported model."
        );
        ensure!(
            !self.skill_path.as_os_str().is_empty(),
            "Choose your dictionary SKILL.md in Settings"
        );
        let name = catalog
            .skills
            .iter()
            .find(|s| s.path == self.skill_path)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "dict".into());
        Ok(Setup {
            api_provider: None,
            api_endpoint: None,
            executable: catalog.executable.clone(),
            cli_version: catalog.cli_version.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            service_tier: Some(if self.fast_mode {
                ServiceTier::Fast
            } else {
                ServiceTier::Standard
            }),
            skill_path: self.skill_path.clone(),
            skill_name: name,
        })
    }

    pub fn same_generation_settings(&self, other: &Self) -> bool {
        self.api == other.api
            && self.model == other.model
            && self.effort == other.effort
            && self.fast_mode == other.fast_mode
            && self.skill_path == other.skill_path
    }
}

#[derive(Clone, Debug, Default)]
pub struct SettingsState {
    pub preferences: Option<Preferences>,
    pub catalog: Option<Catalog>,
    pub cached: bool,
    pub diagnostic: Option<String>,
}

impl SettingsState {
    pub fn setup(&self) -> Result<Setup> {
        self.preferences
            .as_ref()
            .context("Open Settings to finish setup")?
            .setup(self.catalog.as_ref())
    }

    pub fn api_enabled(&self) -> bool {
        self.preferences.as_ref().is_some_and(|p| p.api.enabled)
    }
}
