//! API model presets and the thinking controls used by Settings and Chat Completions.
use anyhow::{Result, ensure};
use serde_json::{Value, json};

use crate::settings::Provider;

pub const PROVIDER_DEFAULT: &str = "default";

#[derive(Clone, Copy)]
pub enum Thinking {
    Unavailable,
    OpenAi(&'static [&'static str]),
    DeepSeek,
}

impl Thinking {
    pub fn efforts(self) -> &'static [&'static str] {
        match self {
            Self::Unavailable => &[],
            Self::OpenAi(efforts) => efforts,
            Self::DeepSeek => &["off", "low", "high", "max"],
        }
    }

    pub fn validate(self, effort: &str) -> Result<()> {
        ensure!(
            effort == PROVIDER_DEFAULT || self.efforts().contains(&effort),
            "Choose a supported thinking effort for this API model"
        );
        Ok(())
    }

    pub(crate) fn apply(self, effort: &str, body: &mut Value) -> Result<()> {
        self.validate(effort)?;
        if effort == PROVIDER_DEFAULT {
            return Ok(());
        }
        if matches!(self, Self::DeepSeek) {
            if effort == "off" {
                body["thinking"] = json!({"type": "disabled"});
                return Ok(());
            }
            body["thinking"] = json!({"type": "enabled"});
        }
        body["reasoning_effort"] = json!(effort);
        Ok(())
    }
}

const GPT_54: Thinking = Thinking::OpenAi(&["none", "low", "medium", "high", "xhigh"]);

impl Provider {
    pub fn models(self) -> &'static [(&'static str, Thinking)] {
        match self {
            Self::OpenAi => &[
                ("gpt-4.1-mini", Thinking::Unavailable),
                ("gpt-5.4-mini", GPT_54),
                ("gpt-5.4", GPT_54),
            ],
            Self::DeepSeek => &[
                ("deepseek-flash", Thinking::DeepSeek),
                ("deepseek-v4-pro", Thinking::DeepSeek),
            ],
            Self::Custom => &[],
        }
    }

    pub fn thinking(self, model: &str) -> Thinking {
        if self == Self::Custom {
            return Thinking::OpenAi(&["none", "minimal", "low", "medium", "high", "xhigh", "max"]);
        }
        self.models()
            .iter()
            .find(|(id, _)| *id == model)
            .map_or(Thinking::Unavailable, |(_, thinking)| *thinking)
    }
}

pub fn effort_label(effort: &str) -> &str {
    match effort {
        PROVIDER_DEFAULT => "Provider default",
        "none" | "off" => "Off",
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra high",
        "max" => "Max",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_choices_encode_the_provider_specific_request_fields() {
        for (provider, model, effort, expected) in [
            (
                Provider::DeepSeek,
                "deepseek-flash",
                PROVIDER_DEFAULT,
                json!({}),
            ),
            (
                Provider::DeepSeek,
                "deepseek-flash",
                "off",
                json!({"thinking":{"type":"disabled"}}),
            ),
            (
                Provider::DeepSeek,
                "deepseek-v4-pro",
                "max",
                json!({"thinking":{"type":"enabled"},"reasoning_effort":"max"}),
            ),
            (
                Provider::OpenAi,
                "gpt-5.4-mini",
                "none",
                json!({"reasoning_effort":"none"}),
            ),
            (
                Provider::OpenAi,
                "gpt-5.4",
                "xhigh",
                json!({"reasoning_effort":"xhigh"}),
            ),
            (
                Provider::OpenAi,
                "gpt-4.1-mini",
                PROVIDER_DEFAULT,
                json!({}),
            ),
            (Provider::Custom, "local-model", PROVIDER_DEFAULT, json!({})),
            (
                Provider::Custom,
                "local-model",
                "high",
                json!({"reasoning_effort":"high"}),
            ),
        ] {
            let mut fields = json!({});
            provider.thinking(model).apply(effort, &mut fields).unwrap();
            assert_eq!(fields, expected, "{provider:?} {model} {effort}");
        }

        for (provider, model, effort) in [
            (Provider::OpenAi, "gpt-4.1-mini", "high"),
            (Provider::OpenAi, "unknown-id", "low"),
            (Provider::DeepSeek, "deepseek-flash", "medium"),
            (Provider::Custom, "local-model", "bogus"),
        ] {
            assert!(
                provider
                    .thinking(model)
                    .apply(effort, &mut json!({}))
                    .is_err()
            );
        }
    }
}
