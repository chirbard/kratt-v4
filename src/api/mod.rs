mod chat;
mod embed;
mod logbook;

use std::error::Error;

const OPENROUTER_CHAT_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const OPENROUTER_EMBED_URL: &str = "https://openrouter.ai/api/v1/embeddings";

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

pub trait EmbeddingClient: Send + Sync {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f64>>, Box<dyn Error + Send + Sync>>;
}

pub fn new_chat_client(api_key: String, model: String) -> impl ChatClient {
    chat::OpenRouterChatClient::new(api_key, model)
}

pub fn new_embed_client(api_key: String, model: String) -> impl EmbeddingClient {
    embed::OpenRouterEmbedClient::new(api_key, model)
}
