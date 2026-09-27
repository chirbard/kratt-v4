use std::error::Error;
use std::time::{Duration, Instant};

use reqwest::blocking::Client;
use serde_json::{Map, Value};

use super::{ChoiceQuestion, Costed, DecisionClient, OPENROUTER_SYSTEM_ONE_URL};

// Every request carries exactly one question, always under this name, so the
// answer is found in the same place every time.
const QUESTION: &str = "decision";
const TIMEOUT_SECONDS: u64 = 20;

// Jev (TypeSafe's System One model) through OpenRouter. It does not write
// text: it answers a typed question about the state with probabilities. The
// wire format was taken from typesafe-sdk 0.7.1 and checked with a live call.
pub(super) struct OpenRouterJevClient {
    api_key: String,
    model: String,
}

impl OpenRouterJevClient {
    pub(super) fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }

    // Logged exactly like chat calls: every request that reaches a model is
    // on disk, so a wrong pick can be read back with the notes it chose from.
    fn post(&self, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
        let started = Instant::now();
        let outcome = send_decision(&self.api_key, body);
        let recorded = match &outcome {
            Ok(response) => Ok(response.clone()),
            Err(err) => Err(err.to_string()),
        };
        if let Err(err) = super::logbook::record_call(body, &recorded, started.elapsed().as_millis())
        {
            eprintln!("logbook: could not record call: {err}");
        }
        outcome
    }
}

impl DecisionClient for OpenRouterJevClient {
    fn choose(
        &self,
        state: &str,
        instructions: &str,
        options: &[(String, String)],
    ) -> Result<String, Box<dyn Error + Send + Sync>> {
        let question = choice_question(instructions, options);
        let response = self.post(&request_body(&self.model, state, question))?;
        parse_choice(&response)
    }

    fn yes_probability(
        &self,
        state: &str,
        instructions: &Value,
    ) -> Result<f64, Box<dyn Error + Send + Sync>> {
        let question = noul_question(instructions);
        let response = self.post(&request_body(&self.model, state, question))?;
        parse_noul(&response)
    }

    fn yes_probabilities(
        &self,
        state: &str,
        instructions: &[Value],
    ) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>> {
        let response = self.post(&batch_body(&self.model, state, instructions))?;
        Ok(Costed {
            value: parse_batch(&response, instructions.len())?,
            cost: response["usage"]["cost"].as_f64(),
        })
    }

    fn choose_many(
        &self,
        state: &str,
        questions: &[ChoiceQuestion],
    ) -> Result<Costed<Vec<String>>, Box<dyn Error + Send + Sync>> {
        let response = self.post(&choice_batch_body(&self.model, state, questions))?;
        Ok(Costed {
            value: parse_choice_batch(&response, questions.len())?,
            cost: response["usage"]["cost"].as_f64(),
        })
    }
}

fn send_decision(api_key: &str, body: &Value) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let response = Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SECONDS))
        .build()?
        .post(OPENROUTER_SYSTEM_ONE_URL)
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

fn request_body(model: &str, state: &str, question: Value) -> Value {
    let mut questions = Map::new();
    questions.insert(QUESTION.to_string(), question);
    body_with_questions(model, state, questions)
}

fn batch_body(model: &str, state: &str, instructions: &[Value]) -> Value {
    let mut questions = Map::new();
    let mut index = 0usize;
    while index < instructions.len() {
        questions.insert(batch_name(index), noul_question(&instructions[index]));
        index += 1;
    }
    body_with_questions(model, state, questions)
}

fn choice_batch_body(model: &str, state: &str, questions: &[ChoiceQuestion]) -> Value {
    let mut batch = Map::new();
    let mut index = 0usize;
    while index < questions.len() {
        let question = &questions[index];
        batch.insert(batch_name(index), choice_question(&question.instructions, &question.options));
        index += 1;
    }
    body_with_questions(model, state, batch)
}

// Answers come back keyed by question name, so the name carries the position.
fn batch_name(index: usize) -> String {
    format!("q{}", index + 1)
}

fn body_with_questions(model: &str, state: &str, questions: Map<String, Value>) -> Value {
    let mut body = Map::new();
    body.insert("model".to_string(), Value::String(model.to_string()));
    body.insert("state".to_string(), Value::String(state.to_string()));
    body.insert("questions".to_string(), Value::Object(questions));
    Value::Object(body)
}

fn choice_question(instructions: &str, options: &[(String, String)]) -> Value {
    let mut criteria = Map::new();
    for (label, description) in options {
        criteria.insert(label.clone(), Value::String(description.clone()));
    }
    let mut question = Map::new();
    question.insert("type".to_string(), Value::String("choice".to_string()));
    question.insert("instructions".to_string(), Value::String(instructions.to_string()));
    question.insert("criteria".to_string(), Value::Object(criteria));
    Value::Object(question)
}

fn noul_question(instructions: &Value) -> Value {
    let mut question = Map::new();
    question.insert("type".to_string(), Value::String("noul".to_string()));
    question.insert("instructions".to_string(), instructions.clone());
    Value::Object(question)
}

fn parse_choice(response: &Value) -> Result<String, Box<dyn Error + Send + Sync>> {
    match response["answers"][QUESTION]["choice"].as_str() {
        Some(label) => Ok(label.to_string()),
        None => Err(format!("choice answer missing in {response}").into()),
    }
}

fn parse_batch(response: &Value, count: usize) -> Result<Vec<f64>, Box<dyn Error + Send + Sync>> {
    let mut probabilities = Vec::new();
    let mut index = 0usize;
    while index < count {
        let name = batch_name(index);
        match response["answers"][name.as_str()]["noul"].as_f64() {
            Some(probability) => probabilities.push(probability),
            None => return Err(format!("noul answer {name} missing in {response}").into()),
        }
        index += 1;
    }
    Ok(probabilities)
}

fn parse_choice_batch(response: &Value, count: usize) -> Result<Vec<String>, Box<dyn Error + Send + Sync>> {
    let mut labels = Vec::new();
    let mut index = 0usize;
    while index < count {
        let name = batch_name(index);
        match response["answers"][name.as_str()]["choice"].as_str() {
            Some(label) => labels.push(label.to_string()),
            None => return Err(format!("choice answer {name} missing in {response}").into()),
        }
        index += 1;
    }
    Ok(labels)
}

fn parse_noul(response: &Value) -> Result<f64, Box<dyn Error + Send + Sync>> {
    match response["answers"][QUESTION]["noul"].as_f64() {
        Some(probability) => Ok(probability),
        None => Err(format!("noul answer missing in {response}").into()),
    }
}

#[cfg(test)]
#[path = "jev_tests.rs"]
mod tests;
