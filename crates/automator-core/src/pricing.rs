use crate::{
    db::Database,
    models::{ModelPricing, PricingCacheEntry, RunMetrics},
};
use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::Value;

pub const MODELS_DEV_API_URL: &str = "https://models.dev/api.json";

/// Fetches `https://models.dev/api.json`, parses all model pricing entries,
/// replaces the local SQLite pricing cache, and updates `pricing_last_synced_at`.
pub async fn sync_models_dev(db: &Database) -> Result<usize> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()?;
    let body: Value = client
        .get(MODELS_DEV_API_URL)
        .send()
        .await
        .context("failed to fetch models.dev/api.json")?
        .error_for_status()
        .context("models.dev returned HTTP error")?
        .json()
        .await
        .context("failed to parse models.dev JSON")?;

    let now = Utc::now().to_rfc3339();
    let entries = parse_models_dev_json(&body, &now);
    let count = entries.len();
    db.replace_pricing_cache(&entries)?;

    let mut settings = db.get_settings()?;
    settings.pricing_last_synced_at = Some(now);
    db.save_settings(&settings)?;
    Ok(count)
}

/// Parses the top-level `{ "<provider>": { "models": { "<model_id>": { "name": ..., "cost": { ... } } } } }`
/// structure published by `https://models.dev/api.json`.
pub fn parse_models_dev_json(root: &Value, fetched_at: &str) -> Vec<PricingCacheEntry> {
    let mut entries = Vec::new();
    let Some(providers) = root.as_object() else {
        return entries;
    };
    for (provider_id, provider_val) in providers {
        let Some(models) = provider_val.get("models").and_then(Value::as_object) else {
            continue;
        };
        for (model_id, model_val) in models {
            let Some(cost) = model_val.get("cost").and_then(Value::as_object) else {
                continue;
            };
            let input = cost.get("input").and_then(Value::as_f64).unwrap_or(0.0);
            let output = cost.get("output").and_then(Value::as_f64).unwrap_or(0.0);
            let cache_read = cost
                .get("cache_read")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let cache_write = cost
                .get("cache_write")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if !input.is_finite()
                || !output.is_finite()
                || !cache_read.is_finite()
                || !cache_write.is_finite()
            {
                continue;
            }
            let display_name = model_val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(model_id)
                .to_string();
            entries.push(PricingCacheEntry {
                provider: provider_id.clone(),
                model_id: model_id.clone(),
                display_name,
                pricing: ModelPricing {
                    input_per_million: input.max(0.0),
                    output_per_million: output.max(0.0),
                    cache_read_per_million: cache_read.max(0.0),
                    cache_write_per_million: cache_write.max(0.0),
                },
                fetched_at: fetched_at.to_string(),
            });
        }
    }
    entries
}

/// Computes USD cost from token buckets using the given pricing rates.
pub fn compute_cost(metrics: &RunMetrics, pricing: &ModelPricing) -> Option<f64> {
    if metrics.input_tokens.is_none()
        && metrics.output_tokens.is_none()
        && metrics.reasoning_tokens.is_none()
        && metrics.cache_read_tokens.is_none()
        && metrics.cache_write_tokens.is_none()
    {
        return None;
    }
    let input = metrics.input_tokens.unwrap_or(0) as f64;
    let output = metrics.output_tokens.unwrap_or(0) as f64;
    let reasoning = metrics.reasoning_tokens.unwrap_or(0) as f64;
    let cache_read = metrics.cache_read_tokens.unwrap_or(0) as f64;
    let cache_write = metrics.cache_write_tokens.unwrap_or(0) as f64;

    Some(
        (input * pricing.input_per_million
            + (output + reasoning) * pricing.output_per_million
            + cache_read * pricing.cache_read_per_million
            + cache_write * pricing.cache_write_per_million)
            / 1_000_000.0,
    )
}

/// Applies pricing priority:
/// 1. Model manual override
/// 2. Cached `models.dev` rate
/// 3. Native tool-reported cost (unchanged)
pub fn apply_pricing(
    metrics: &mut RunMetrics,
    manual_pricing: Option<&ModelPricing>,
    cached_pricing: Option<&ModelPricing>,
) {
    let effective = manual_pricing.or(cached_pricing);
    if let Some(pricing) = effective {
        if let Some(cost) = compute_cost(metrics, pricing) {
            metrics.cost_usd = Some(cost);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_models_dev_and_computes_cost() {
        let sample = json!({
            "anthropic": {
                "models": {
                    "claude-opus-5-5": {
                        "name": "Claude Opus 5.5",
                        "cost": {
                            "input": 15.0,
                            "output": 75.0,
                            "cache_read": 1.5,
                            "cache_write": 18.75
                        }
                    }
                }
            }
        });
        let entries = parse_models_dev_json(&sample, "2026-12-20T00:00:00Z");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].provider, "anthropic");
        assert_eq!(entries[0].model_id, "claude-opus-5-5");

        let mut m = RunMetrics {
            input_tokens: Some(100_000),
            output_tokens: Some(10_000),
            reasoning_tokens: Some(5_000),
            cache_read_tokens: Some(200_000),
            cache_write_tokens: Some(50_000),
            ..Default::default()
        };
        apply_pricing(&mut m, None, Some(&entries[0].pricing));
        // 0.1*15 + 0.015*75 + 0.2*1.5 + 0.05*18.75 = 1.5 + 1.125 + 0.3 + 0.9375 = 3.8625
        let cost = m.cost_usd.unwrap();
        assert!((cost - 3.8625).abs() < 1e-6, "got {cost}");
    }
}
