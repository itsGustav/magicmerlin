//! Brain — local LLM integration for natural-language reasoning.
//!
//! Connects to a local LM Studio (OpenAI-compatible) endpoint and can also
//! fall back to the MagicMerlin gateway's AI endpoints. Used by the TUI to
//! answer questions, summarize gateway data, and execute natural-language
//! commands.

use anyhow::{anyhow, Result};
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

/// Configuration for the Brain's LLM backend.
#[derive(Debug, Clone)]
pub struct BrainConfig {
    pub endpoint: String,
    pub model: String,
    pub api_key: Option<String>,
    pub temperature: f32,
    pub max_tokens: u32,
}

impl Default for BrainConfig {
    fn default() -> Self {
        Self {
            endpoint: "http://127.0.0.1:1234/v1/chat/completions".to_string(),
            model: "gpt-oss-120b".to_string(),
            api_key: None,
            temperature: 0.7,
            max_tokens: 1000,
        }
    }
}

/// A single message in a conversation with the Brain.
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

/// The Brain: sends prompts to an LLM and returns reasoned responses.
pub struct Brain {
    client: Client,
    config: BrainConfig,
}

impl Brain {
    /// Create a new Brain with default config (local LM Studio).
    pub fn new() -> Self {
        Self::with_config(BrainConfig::default())
    }

    /// Create a Brain with custom config.
    pub fn with_config(config: BrainConfig) -> Self {
        Self {
            client: Client::new(),
            config,
        }
    }

    /// Send a prompt to the LLM and return the response text.
    pub async fn think(&self, prompt: &str, context: &str) -> Result<String> {
        let messages: Vec<Value> = vec![
            json!({"role": "system", "content": context}),
            json!({"role": "user", "content": prompt}),
        ];

        let req = json!({
            "model": self.config.model,
            "messages": messages,
            "temperature": self.config.temperature,
            "max_tokens": self.config.max_tokens,
            "stream": false
        });

        let mut req_builder = self
            .client
            .post(&self.config.endpoint)
            .json(&req)
            .timeout(Duration::from_secs(30));

        if let Some(ref key) = self.config.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let resp = req_builder
            .send()
            .await
            .map_err(|e| anyhow!("LLM connection failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("LLM API error {status}: {body}"));
        }

        let data: Value = resp.json().await.map_err(|e| anyhow!("parse LLM response: {e}"))?;

        let content = data["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();

        if content.is_empty() {
            return Err(anyhow!("LLM returned empty response"));
        }

        Ok(content)
    }

    /// Ask the Brain about MagicMerlin gateway data. The context includes
    /// the current gateway state so the LLM can give informed answers.
    pub async fn ask_about_gateway(
        &self,
        question: &str,
        gateway_context: &str,
    ) -> Result<String> {
        let context = format!(
            "You are the MagicMerlin TUI brain. You have access to a local MagicMerlin \
             gateway running on the user's machine. Here is the current gateway state:\n\n{gateway_context}\n\n \
             Answer the user's question concisely and accurately based on this context. \
             If the answer requires data not in the context, say so clearly."
        );
        self.think(question, &context).await
    }

    /// Execute a natural-language command. The Brain interprets the command
    /// and returns a structured response the TUI can act on.
    pub async fn interpret_command(&self, command: &str, context: &str) -> Result<String> {
        let ctx = format!(
            "{context}\n\nYou are a command interpreter for the MagicMerlin CLI. \
             The user typed a natural-language command. Interpret it and return \
             a JSON object with keys: \"action\" (one of: list_agents, list_sessions, \
             list_cron, list_logs, gateway_status, unknown), \"target\" (optional string), \
             and \"explanation\" (one sentence). Return ONLY the JSON, no markdown."
        );
        self.think(command, &ctx).await
    }
}

impl Default for Brain {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_sensible_values() {
        let cfg = BrainConfig::default();
        assert!(!cfg.endpoint.is_empty());
        assert!(!cfg.model.is_empty());
        assert_eq!(cfg.temperature, 0.7);
    }
}
