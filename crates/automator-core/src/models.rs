use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Opencode,
    Claude,
    Codex,
    Pi,
    Agy,
}

impl Tool {
    pub const ALL: [Tool; 5] = [
        Tool::Opencode,
        Tool::Claude,
        Tool::Codex,
        Tool::Pi,
        Tool::Agy,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Tool::Opencode => "opencode",
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Pi => "pi",
            Tool::Agy => "agy",
        }
    }

    pub fn binary(self) -> &'static str {
        self.as_str()
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "opencode" => Some(Tool::Opencode),
            "claude" => Some(Tool::Claude),
            "codex" => Some(Tool::Codex),
            "pi" => Some(Tool::Pi),
            "agy" => Some(Tool::Agy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Queued,
    Running,
    Done,
    Stopped,
    Failed,
    Interrupted,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Queued => "queued",
            RunStatus::Running => "running",
            RunStatus::Done => "done",
            RunStatus::Stopped => "stopped",
            RunStatus::Failed => "failed",
            RunStatus::Interrupted => "interrupted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "queued" => Some(RunStatus::Queued),
            "running" => Some(RunStatus::Running),
            "done" => Some(RunStatus::Done),
            "stopped" => Some(RunStatus::Stopped),
            "failed" => Some(RunStatus::Failed),
            "interrupted" => Some(RunStatus::Interrupted),
            _ => None,
        }
    }

    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            RunStatus::Stopped | RunStatus::Failed | RunStatus::Interrupted
        )
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            RunStatus::Done | RunStatus::Stopped | RunStatus::Failed | RunStatus::Interrupted
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelPricing {
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cache_read_per_million: f64,
    pub cache_write_per_million: f64,
}

impl ModelPricing {
    pub fn validate(&self) -> anyhow::Result<()> {
        for (name, rate) in [
            ("input_per_million", self.input_per_million),
            ("output_per_million", self.output_per_million),
            ("cache_read_per_million", self.cache_read_per_million),
            ("cache_write_per_million", self.cache_write_per_million),
        ] {
            if !rate.is_finite() || rate < 0.0 {
                anyhow::bail!("pricing.{name} must be a finite non-negative number");
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub benchmarks_root: String,
    pub max_concurrency: usize,
    pub terminal_cmd: String,
    pub active_model_ids: Vec<String>,
    pub pricing_last_synced_at: Option<String>,
    #[serde(default = "default_ui_zoom")]
    pub ui_zoom: f32,
}

fn default_ui_zoom() -> f32 {
    1.0
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            benchmarks_root: "~/benchmarks".into(),
            max_concurrency: 4,
            terminal_cmd: "kitty".into(),
            active_model_ids: vec![],
            pricing_last_synced_at: None,
            ui_zoom: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Environment {
    pub id: String,
    pub name: String,
    pub steps: Vec<String>,
    #[serde(default)]
    pub env_vars: BTreeMap<String, String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    pub id: String,
    pub slug: String,
    pub display_name: String,
    pub tool: Tool,
    pub provider: String,
    pub model_id: String,
    pub args: BTreeMap<String, serde_json::Value>,
    pub manual_pricing: Option<ModelPricing>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub model_ids: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestSpec {
    pub id: String,
    pub slug: String,
    pub display_name: String,
    pub environment_id: Option<String>,
    pub prompt: String,
    pub pre_steps: Vec<String>,
    pub post_steps: Vec<String>,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub test_id: String,
    pub test_display_name: String,
    pub model_id: String,
    pub model_display_name: String,
    pub tool: Tool,
    pub test_slug_resolved: String,
    pub project_dir: String,
    pub log_path: String,
    pub status: RunStatus,
    pub queue_order: i64,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub duration_seconds: Option<u64>,
    pub error: Option<String>,
    pub native_session_id: Option<String>,
    pub native_reopen_cmd: Option<String>,
    pub tool_version: Option<String>,
    pub input_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingCacheEntry {
    pub provider: String,
    pub model_id: String,
    pub display_name: String,
    pub pricing: ModelPricing,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RunMetrics {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
    pub session_id: Option<String>,
    pub tool_version: Option<String>,
}

#[derive(Debug, Clone)]
pub enum SchedulerEvent {
    RunsChanged,
    LogAppended { run_id: String, chunk: String },
    Error(String),
}
