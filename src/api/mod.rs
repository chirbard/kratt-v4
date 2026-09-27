mod chat;
mod embed;
mod jev;
mod logbook;
mod rerank;

use std::error::Error;

const OPENROUTER_CHAT_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const OPENROUTER_EMBED_URL: &str = "https://openrouter.ai/api/v1/embeddings";
const OPENROUTER_SYSTEM_ONE_URL: &str = "https://openrouter.ai/api/v1/systemone";
const OPENROUTER_RERANK_URL: &str = "https://openrouter.ai/api/v1/rerank";

// Plain completion stays for smoke checks; gateway conversations use the
// bounded tool-calling method below. Neither path streams.
pub trait ChatClient: Send + Sync {
    fn complete(
        &self,
        system: Option<&str>,
        prompt: &str,
    ) -> Result<String, Box<dyn Error + Send + Sync>>;

    fn complete_with_tools(
        &self,
        messages: &mut Vec<serde_json::Value>,
        tools: &[serde_json::Value],
        executor: &dyn ToolExecutor,
    ) -> Result<String, Box<dyn Error + Send + Sync>>;
}

pub trait ToolExecutor {
    fn execute(
        &self,
        name: &str,
        arguments: &serde_json::Value,
    ) -> Result<String, Box<dyn Error + Send + Sync>>;
}

// A result together with what the provider says it cost. `None` means the
// provider did not report one -- shown as unknown, never guessed.
pub struct Costed<T> {
    pub value: T,
    pub cost: Option<f64>,
}

pub trait EmbeddingClient: Send + Sync {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, Box<dyn Error + Send + Sync>>;

    // Defaults to "cost unknown", so test fakes only implement `embed`.
    fn embed_costed(
        &self,
        texts: &[String],
    ) -> Result<Costed<Vec<Vec<f64>>>, Box<dyn Error + Send + Sync>> {
        Ok(Costed {
            value: self.embed(texts)?,
            cost: None,
        })
    }
}

// A decision model answers a typed question with probabilities instead of
// writing text, so it cannot invent a note: `choose` returns one of the option
// labels it was given. Its confidence is deliberately not returned -- on Jev it
// sits near 1.0 whether the pick is right or wrong -- and stays in the log.
// One multiple-choice question: labels mapped to what each option says.
pub struct ChoiceQuestion {
    pub instructions: String,
    pub options: Vec<(String, String)>,
}

pub trait DecisionClient: Send + Sync {
    fn choose(
        &self,
        state: &str,
        instructions: &str,
        options: &[(String, String)],
    ) -> Result<String, Box<dyn Error + Send + Sync>>;

    fn yes_probability(
        &self,
        state: &str,
        instructions: &serde_json::Value,
    ) -> Result<f64, Box<dyn Error + Send + Sync>>;

    // Many yes/no questions about one state, in one call. Each is judged on
    // its own, so the answers are comparable scores -- which is what ranking
    // needs, and what a single choice cannot give.
    fn yes_probabilities(
        &self,
        state: &str,
        instructions: &[serde_json::Value],
    ) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>>;

    // Many choice questions about one state, in one call, each judged on its
    // own. Returns the chosen label per question, in order.
    fn choose_many(
        &self,
        state: &str,
        questions: &[ChoiceQuestion],
    ) -> Result<Costed<Vec<String>>, Box<dyn Error + Send + Sync>>;
}

// Scores each document's relevance to the query, one number per document in
// input order. Used only by --compare, as the baseline for Jev.
pub trait RerankClient: Send + Sync {
    fn rerank(
        &self,
        query: &str,
        documents: &[String],
    ) -> Result<Costed<Vec<f64>>, Box<dyn Error + Send + Sync>>;
}

pub fn new_rerank_client(api_key: String, model: String) -> impl RerankClient {
    rerank::OpenRouterRerankClient::new(api_key, model)
}

pub fn new_chat_client(api_key: String, model: String) -> impl ChatClient {
    chat::OpenRouterChatClient::new(api_key, model)
}

pub fn new_embed_client(api_key: String, model: String) -> impl EmbeddingClient {
    embed::OpenRouterEmbedClient::new(api_key, model)
}

pub fn new_decision_client(api_key: String, model: String) -> impl DecisionClient {
    jev::OpenRouterJevClient::new(api_key, model)
}
