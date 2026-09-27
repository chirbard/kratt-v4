use std::error::Error;
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use serde_json::{Value, json};

use super::{Costed, OPENROUTER_RERANK_URL, RerankClient};

const TIMEOUT_SECONDS: u64 = 30;

// A dedicated cross-encoder reranker (Qwen3-Reranker through OpenRouter). It
// is the baseline Jev has to beat: both read query and note together, so a
// Jev win over cosine alone does not say the reader should be Jev.
pub(super) struct OpenRouterRerankClient {
    api_key: String,
    model: String,
}

impl OpenRouterRerankClient {
    pub(super) fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }
}

impl RerankClient for OpenRouterRerankClient {
    fn rerank(
        &self,
        query: &str,
        documents: &[String],
    ) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        let body = json!({"model": self.model, "query": query, "documents": documents});
        let started = Instant::now();
        let outcome = send_rerank(&self.api_key, &body);
        let recorded = match &outcome {
            Ok(response) => Ok(response.clone()),
            Err(err) => Err(err.to_string()),
        };
        if let Err(err) = super::logbook::record_call(&body, &recorded, started.elapsed().as_millis()) {
            eprintln!("logbook: could not record call: {err}");
        }
        let response = outcome?;
        Ok(Costed {
            value: parse_scores(&response, documents.len())?,
            cost: response["usage"]["cost"].as_f64(),
        })
    }
}

fn send_rerank(api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let response = Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECONDS))
        .build()?
        .post(OPENROUTER_RERANK_URL)
        .bearer_auth(api_key)
        .json(body)
        .send()?;
    if response.status().is_success() {
        return Ok(response.json()?);
    }
    let status = response.status();
    let text = response.text().unwrap_or_default();
    Err(format!("HTTP {status}: {text}").into())
}

// Results come back sorted by score, each carrying its input index; scores are
// put back in input order so they line up with the notes that were sent.
fn parse_scores(response: &Value, count: usize) -> Result<Vec<f64>, Box<dyn Error + Send + Sync>> {
    let results = match response["results"].as_array() {
        Some(results) => results,
        None => return Err(format!("rerank results missing in {response}").into()),
    };
    let mut scores: Vec<Option<f64>> = vec![None; count];
    for result in results {
        let index = result["index"].as_u64().unwrap_or(u64::MAX) as usize;
        let score = result["relevance_score"].as_f64();
        if index >= count || score.is_none() {
            return Err(format!("bad rerank result {result}").into());
        }
        scores[index] = score;
    }
    let mut ordered = Vec::new();
    for score in scores {
        match score {
            Some(score) => ordered.push(score),
            None => return Err("rerank response left a document unscored".into()),
        }
    }
    Ok(ordered)
}

#[cfg(test)]
#[path = "rerank_tests.rs"]
mod tests;
