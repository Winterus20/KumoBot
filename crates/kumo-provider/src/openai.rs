mod models;
mod provider;
mod sse;
#[cfg(test)]
mod tests;

pub use models::{fetch_openai_models, infer_api_model_efforts};
pub use provider::{build_openai_request_body, OpenAiCompatProvider};
pub use sse::OpenAiSseParser;

#[cfg(test)]
pub(crate) use models::{
    extract_openai_capabilities, extract_pricing_micro, item_supports_chat_endpoint,
};
#[cfg(test)]
pub(crate) use provider::base_url_extra_headers;

#[cfg(test)]
#[allow(unused_imports)]
use futures_util::StreamExt;

#[cfg(test)]
#[allow(unused_imports)]
use tokio::sync::mpsc;

#[cfg(test)]
#[allow(unused_imports)]
use crate::types::{
    ModelProvider, ProviderError, ProviderRequest, ProviderStreamChunk, ProviderUsage, ToolChoice,
};
