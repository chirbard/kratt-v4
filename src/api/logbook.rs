use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

// Every LLM call lands on disk twice: once as exact JSON, so what was sent can
// be replayed or diffed, and once as a line in a running transcript, so the
// shape of a conversation can be read without opening anything. Markus asked
// for logs of everything that goes into a prompt; the tool results are part of
// that, because they become the next prompt.
pub(super) fn record_call(
    request: &Value,
    outcome: &Result<Value, String>,
    milliseconds: u128,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let record = match outcome {
        Ok(response) => json!({
            "at": crate::timeutil::timestamp_now(),
            "duration_ms": milliseconds,
            "request": request,
            "response": response,
        }),
        Err(failure) => json!({
            "at": crate::timeutil::timestamp_now(),
            "duration_ms": milliseconds,
            "request": request,
            "error": failure,
        }),
    };
    write_json(sequence, &record)?;
    append_transcript(&call_summary(sequence, request, outcome, milliseconds))?;
    Ok(())
}

// Tool calls never appear in a request of their own, so without this the only
// record of what a tool returned is wherever it happened to be quoted back.
pub(super) fn record_tool(name: &str, arguments: &Value, result: &str) {
    let summary = format!(
        "\n--- tool {name} {arguments}\n{}\n",
        indent(result.trim_end())
    );
    if let Err(err) = append_transcript(&summary) {
        eprintln!("logbook: could not record tool call: {err}");
    }
}

fn write_json(sequence: u64, record: &Value) -> Result<(), Box<dyn Error + Send + Sync>> {
    let directory = crate::paths::data_file("logs");
    std::fs::create_dir_all(&directory)?;
    let stamp = crate::timeutil::timestamp_now().replace([':', '.'], "-");
    let path = format!("{directory}/{stamp}-{sequence}.json");
    std::fs::write(path, serde_json::to_vec_pretty(record)?)?;
    Ok(())
}

fn append_transcript(text: &str) -> Result<(), Box<dyn Error + Send + Sync>> {
    use std::io::Write;
    let directory = crate::paths::data_file("logs");
    std::fs::create_dir_all(&directory)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("{directory}/transcript.log"))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

fn indent(text: &str) -> String {
    let mut indented = String::new();
    for line in text.lines() {
        indented.push_str("    ");
        indented.push_str(line);
        indented.push('\n');
    }
    indented
}

// The transcript is for reading, so it carries the whole prompt rather than a
// summary of it: the point is to see exactly what the model saw.
fn call_summary(
    sequence: u64,
    request: &Value,
    outcome: &Result<Value, String>,
    milliseconds: u128,
) -> String {
    let mut summary = format!(
        "\n===== call {sequence} at {} ({milliseconds} ms) model={}\n",
        crate::timeutil::timestamp_now(),
        request["model"].as_str().unwrap_or("?")
    );
    if let Some(messages) = request["messages"].as_array() {
        for message in messages {
            summary.push_str(&render_message(message));
        }
    }
    if let Some(questions) = request["questions"].as_object() {
        summary.push_str(&render_decision_request(&request["state"], questions));
    }
    if let Some(documents) = request["documents"].as_array() {
        summary.push_str(&render_rerank_request(&request["query"], documents));
    }
    summary.push_str(&render_outcome(outcome));
    summary
}

// Decision-model calls (Jev) carry a state and typed questions instead of
// chat messages. Every option is printed in full: when a pick is wrong, the
// question is always which notes it was choosing between.
fn render_decision_request(state: &Value, questions: &serde_json::Map<String, Value>) -> String {
    let mut rendered = format!("\n-- state\n{}", indent(&text_of(state)));
    for (name, question) in questions {
        rendered.push_str(&format!(
            "\n-- question {name} ({})\n{}",
            question["type"].as_str().unwrap_or("?"),
            indent(&text_of(&question["instructions"]))
        ));
        if let Some(criteria) = question["criteria"].as_object() {
            for (label, description) in criteria {
                rendered.push_str(&format!("    [{label}]\n{}", indent(&indent(&text_of(description)))));
            }
        }
    }
    rendered
}

fn text_of(value: &Value) -> String {
    match value.as_str() {
        Some(text) => text.to_string(),
        None => value.to_string(),
    }
}

fn render_message(message: &Value) -> String {
    let role = message["role"].as_str().unwrap_or("?");
    let content = match message["content"].as_str() {
        Some(content) => content.to_string(),
        None => String::new(),
    };
    let mut rendered = format!("\n-- {role}\n{}", indent(&content));
    if let Some(calls) = message["tool_calls"].as_array() {
        for call in calls {
            rendered.push_str(&format!(
                "    [calls {} {}]\n",
                call["function"]["name"].as_str().unwrap_or("?"),
                call["function"]["arguments"].as_str().unwrap_or("")
            ));
        }
    }
    rendered
}

fn render_outcome(outcome: &Result<Value, String>) -> String {
    let response = match outcome {
        Ok(response) => response,
        Err(failure) => return format!("\n-- ERROR\n{}", indent(failure)),
    };
    if let Some(answers) = response["answers"].as_object() {
        return render_decision_answers(answers, response);
    }
    if let Some(results) = response["results"].as_array() {
        return render_rerank_results(results, response);
    }
    let message = &response["choices"][0]["message"];
    let mut rendered = String::from("\n-- reply\n");
    if let Some(content) = message["content"].as_str() {
        rendered.push_str(&indent(content));
    }
    if let Some(calls) = message["tool_calls"].as_array() {
        for call in calls {
            rendered.push_str(&format!(
                "    [wants {} {}]\n",
                call["function"]["name"].as_str().unwrap_or("?"),
                call["function"]["arguments"].as_str().unwrap_or("")
            ));
        }
    }
    if let Some(usage) = response.get("usage") {
        rendered.push_str(&format!("    [usage {usage}]\n"));
    }
    rendered
}

// Rerank calls carry a query and documents; every document is printed with
// its index, and the results list which index got which score.
fn render_rerank_request(query: &Value, documents: &[Value]) -> String {
    let mut rendered = format!("\n-- query\n{}", indent(&text_of(query)));
    let mut index = 0usize;
    while index < documents.len() {
        rendered.push_str(&format!("    [document {index}]\n{}", indent(&indent(&text_of(&documents[index])))));
        index += 1;
    }
    rendered
}

fn render_rerank_results(results: &[Value], response: &Value) -> String {
    let mut rendered = String::from("\n-- scores\n");
    for result in results {
        rendered.push_str(&format!(
            "    document {}: {}\n",
            result["index"],
            result["relevance_score"]
        ));
    }
    if let Some(usage) = response.get("usage") {
        rendered.push_str(&format!("    [usage {usage}]\n"));
    }
    rendered
}

fn render_decision_answers(answers: &serde_json::Map<String, Value>, response: &Value) -> String {
    let mut rendered = String::from("\n-- answers\n");
    for (name, answer) in answers {
        rendered.push_str(&format!("    {name}: {answer}\n"));
    }
    if let Some(usage) = response.get("usage") {
        rendered.push_str(&format!("    [usage {usage}]\n"));
    }
    rendered
}

#[cfg(test)]
#[path = "logbook_tests.rs"]
mod tests;
