use cognis_core::Config;
use serial_test::serial;

#[test]
#[serial]
fn config_falls_back_to_defaults() {
    // Clear env to force defaults
    for k in [
        "SEARXNG_URL",
        "OLLAMA_URLS",
        "QDRANT_URL",
        "QDRANT_API_KEY",
        "DATABASE_URL",
        "OLLAMA_PLANNER_MODEL",
        "OLLAMA_SYNTH_MODEL",
        "OLLAMA_EMBED_MODEL",
        "ML_URL",
    ] {
        std::env::remove_var(k);
    }

    let cfg = Config::from_env();
    assert_eq!(cfg.searxng_url, "http://localhost:8888");
    assert_eq!(cfg.ollama_urls, vec!["http://127.0.0.1:11434".to_string()]);
    assert_eq!(cfg.qdrant_url, "http://localhost:6333");
    assert_eq!(cfg.planner_model, "qwen2.5:1.5b");
    assert_eq!(cfg.ml_url, "http://localhost:8090");
}

#[test]
#[serial]
fn config_parses_multiple_ollama_urls() {
    std::env::set_var(
        "OLLAMA_URLS",
        "http://a:11434, http://b:11434 ,http://c:11434",
    );
    let cfg = Config::from_env();
    assert_eq!(
        cfg.ollama_urls,
        vec![
            "http://a:11434".to_string(),
            "http://b:11434".to_string(),
            "http://c:11434".to_string(),
        ]
    );
    std::env::remove_var("OLLAMA_URLS");
}
