use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;

use crate::{
    model::{Attempt, AttemptStatus, Failure, Setup, Usage, now},
    settings::ApiKey,
};

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
    model: Option<String>,
    #[serde(default)]
    usage: Option<TokenCounts>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<String>,
}

#[derive(Default, Deserialize)]
struct TokenCounts {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    prompt_cache_hit_tokens: Option<u64>,
    prompt_tokens_details: Option<PromptDetails>,
    completion_tokens_details: Option<CompletionDetails>,
}

#[derive(Deserialize)]
struct PromptDetails {
    cached_tokens: Option<u64>,
}
#[derive(Deserialize)]
struct CompletionDetails {
    reasoning_tokens: Option<u64>,
}

async fn complete(
    endpoint: &str,
    setup: &Setup,
    prompt: String,
    key: ApiKey,
) -> Result<(String, Option<String>, Usage)> {
    let mut body = json!({"model": setup.model, "messages": [{"role": "user", "content": prompt}]});
    let provider = setup
        .api_provider
        .context("Missing API provider on lookup")?;
    provider
        .thinking(&setup.model)
        .apply(&setup.effort, &mut body)?;
    let response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .post(endpoint)
        .bearer_auth(key.0)
        .json(&body)
        .send()
        .await
        .context("Cannot reach the API endpoint")?;
    ensure!(
        response.status().is_success(),
        "API returned HTTP {}",
        response.status()
    );
    let completion: Completion = response
        .json()
        .await
        .context("Invalid chat completions response")?;
    let choice = completion
        .choices
        .into_iter()
        .next()
        .context("API returned no choices")?;
    ensure!(
        choice.finish_reason.as_deref().is_none_or(|r| r == "stop"),
        "API returned an incomplete answer"
    );
    let answer = choice
        .message
        .content
        .filter(|text| !text.trim().is_empty())
        .context("API returned an empty answer")?;
    let counts = completion.usage.unwrap_or_default();
    let usage = Usage {
        input_tokens: counts.prompt_tokens,
        output_tokens: counts.completion_tokens,
        cached_input_tokens: counts
            .prompt_tokens_details
            .and_then(|d| d.cached_tokens)
            .or(counts.prompt_cache_hit_tokens),
        reasoning_output_tokens: counts
            .completion_tokens_details
            .and_then(|d| d.reasoning_tokens),
    };
    usage.validate()?;
    Ok((answer, completion.model, usage))
}

pub(crate) async fn run(
    mut attempt: Attempt,
    prompt: String,
    key: ApiKey,
    mut cancelled: watch::Receiver<bool>,
    submitted: Instant,
) -> Attempt {
    attempt.started_at = Some(now());
    let endpoint = attempt
        .setup
        .api_endpoint
        .as_deref()
        .expect("API setup has endpoint");
    let request = complete(endpoint, &attempt.setup, prompt, key);
    let failure = tokio::select! {
        biased;
        _ = cancelled.changed() => Some((AttemptStatus::Cancelled, Failure::new("cancelled", "Lookup canceled"))),
        result = tokio::time::timeout(Duration::from_secs(180), request) => match result {
            Ok(Ok((answer, model, usage))) => {
                attempt.status = AttemptStatus::Succeeded;
                attempt.first_answer_ms = Some(submitted.elapsed().as_millis() as u64);
                attempt.answer = answer;
                attempt.reported_model = model;
                attempt.usage = usage;
                None
            }
            Ok(Err(error)) => Some((AttemptStatus::Failed, Failure::new("api", format!("{error:#}")))),
            Err(_) => Some((AttemptStatus::TimedOut, Failure::new("timeout", "API request timed out"))),
        }
    };
    if let Some((status, failure)) = failure {
        attempt.status = status;
        attempt.failure = Some(failure);
    }
    attempt.completed_at = Some(now());
    attempt.duration_ms = Some(submitted.elapsed().as_millis() as u64);
    attempt
}
