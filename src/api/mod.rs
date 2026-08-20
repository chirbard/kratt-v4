mod chat;
mod embed;

use std::error::Error;

const OPENROUTER_CHAT_URL: &str = "https://openrouter.ai/api/v1/chat/completions";
const OPENROUTER_EMBED_URL: &str = "https://openrouter.ai/api/v1/embeddings";

// Plain request → response. No streaming, no tool calls: v4 does not need
// them yet, and kratt-v2's 581-line streaming client is not worth carrying
// until it does.
pub trait ChatClient: Send + Sync {
    fn complete(
        &self,
        system: Option<&str>,
        prompt: &str,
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
