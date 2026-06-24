// Orchestrator: query intent parsing, route selection, plan generation.
// Calls planner LLM via Ollama, returns a structured plan for the retriever.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Route {
    DirectAnswer,
    SingleSearch,
    MultiSearch,
    DeepResearch,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub route: Route,
    pub queries: Vec<String>,
    pub freshness_required: bool,
    pub domain_hints: Vec<String>,
}

pub async fn plan(_query: &str) -> anyhow::Result<Plan> {
    // TODO: call planner LLM
    Ok(Plan {
        route: Route::SingleSearch,
        queries: vec![_query.to_string()],
        freshness_required: false,
        domain_hints: vec![],
    })
}
