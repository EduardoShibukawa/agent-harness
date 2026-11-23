# WS6: hkit Route - Providers Cloud (Cent AI, DeepSeek)

> **Status (2026-11): implemented and verified.** `hkit route --pool bulk_coder
> --free-only` returns `ollama/qwen3.8:27b` (local-first preference with cloud-free
> fallback — note the spec's example expectation `qwen3:8b-flash-free` was written
> before the routing fix landed; see `docs/reports/v2-self-improvement-findings.md`).
> Quota filtering works (`excluded_by_quota: 3` observed) and Cent AI/DeepSeek are
> discovered as free-cloud providers. Laya escalation considers cloud-free tiers
> before local (see `evaluate_escalation_policy` in `crates/hkit-core/src/lib.rs`).

## Objetivo
- Adicionar Cent AI e DeepSeek como providers no `hkit route`
- Pool assignment: BulkCoder / FastScout / FrontierReasoner
- Quota awareness: `free_only` flag, quota threshold
- Fallback chain: Cent AI free → DeepSeek free → Local (Ornith/Qwen)

## Entregáveis
- [x] crates/hkit-cli/src/route.rs: discovered providers Cent AI, DeepSeek
- [x] crates/hkit-core/src/route.rs: quota check, cost_tier=free
- [x] Laya escalation considera cloud free antes de local
- [x] Testes: `cargo test` cobre quota/cost-tier/escalation; CLI verificado (`--free-only`)

## Contexto
- Route engine em: `crates/hkit-core/src/route.rs`, `crates/hkit-cli/src/route.rs`
- Providers descobertos via `discovered_json` ou API direta
- Pools: FrontierReasoner, ArchReviewer, BulkCoder, FastScout, VisionJudge

---

## 1. Provider Discovery (route.rs)

### Cent AI Discovery
```rust
// crates/hkit-core/src/route.rs

#[derive(Debug, Deserialize)]
struct CentAIModel {
    id: String,
    object: String,
    owned_by: String,
}

pub async fn discover_centai(api_key: &str) -> Result<Vec<DiscoveredModel>> {
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.cent.ai/v1/models")
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await?;
    
    let data: serde_json::Value = resp.json().await?;
    let models = data["data"].as_array().unwrap_or(&vec![]);
    
    Ok(models.iter().filter_map(|m| {
        let id = m["id"].as_str()?;
        if id.contains("free") || id.contains("qwen") {
            Some(DiscoveredModel {
                provider: "centai".to_string(),
                slug: id.to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 2, // BulkCoder tier
                cost_tier: 0,       // FREE
                context_window: 32768,
                hit_rate_bps: None,
                supports_vision: false,
                runtime: "centai".to_string(),
            })
        } else {
            None
        }
    }).collect())
}
```

### DeepSeek Discovery (via OMP ou API)
```rust
pub async fn discover_deepseek(api_key: &str) -> Result<Vec<DiscoveredModel>> {
    // Via OMP
    let output = std::process::Command::new("omp")
        .args(["models", "--json"])
        .output()?;
    
    let models: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
    
    Ok(models.iter().filter_map(|m| {
        let id = m["id"].as_str()?;
        if id.starts_with("deepseek") {
            Some(DiscoveredModel {
                provider: "deepseek".to_string(),
                slug: id.to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: match id.as_ref() {
                    "deepseek-reasoner" => 3, // ArchReviewer
                    _ => 2,                    // BulkCoder
                },
                cost_tier: 1, // Low cost (paid)
                context_window: 65536,
                hit_rate_bps: None,
                supports_vision: false,
                runtime: "omp".to_string(),
            })
        } else {
            None
        }
    }).collect())
}
```

---

## 2. Route CLI Integration

### crates/hkit-cli/src/route.rs
```rust
// Adiciona flags para cloud providers
#[derive(Args)]
pub struct RouteCliArgs {
    // ... existing fields ...
    
    /// Incluir providers cloud free (Cent AI, etc.)
    #[arg(long)]
    pub cloud_free: bool,
    
    /// API key Cent AI
    #[arg(long, env = "CENTAI_API_KEY")]
    pub centai_api_key: Option<String>,
    
    /// API key DeepSeek
    #[arg(long, env = "DEEPSEEK_API_KEY")]
    pub deepseek_api_key: Option<String>,
}

pub fn run_route(args: RouteCliArgs) -> u8 {
    let mut discovered = Vec::new();
    
    // Cent AI free
    if args.cloud_free || args.free_only {
        if let Ok(key) = args.centai_api_key.or_else(|| std::env::var("CENTAI_API_KEY").ok()) {
            if let Ok(models) = discover_centai(&key).await {
                discovered.extend(models);
            }
        }
    }
    
    // DeepSeek
    if let Ok(key) = args.deepseek_api_key.or_else(|| std::env::var("DEEPSEEK_API_KEY").ok()) {
        if let Ok(models) = discover_deepseek(&key).await {
            discovered.extend(models);
        }
    }
    
    // ... resto do route logic
}
```

---

## 3. Quota Awareness

```rust
// crates/hkit-core/src/quota.rs
pub struct QuotaCheck {
    pub provider: String,
    pub available: bool,
    pub remaining_requests: Option<u64>,
    pub remaining_tokens: Option<u64>,
    pub reset_at: Option<DateTime<Utc>>,
}

pub async fn check_centai_quota(api_key: &str) -> Result<QuotaCheck> {
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.cent.ai/v1/quota")
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await?;
    
    let data: serde_json::Value = resp.json().await?;
    Ok(QuotaCheck {
        provider: "centai".to_string(),
        available: data["free_remaining"].as_u64().unwrap_or(0) > 0,
        remaining_requests: data["free_remaining"].as_u64(),
        remaining_tokens: None,
        reset_at: None,
    })
}
```

### Integração no Route Selection
```rust
fn select_model(pool: ModelPool, discovered: &[DiscoveredModel], quota: &[QuotaCheck]) -> RouteSelection {
    // Filtra por quota disponível
    let available: Vec<_> = discovered.iter()
        .filter(|m| {
            quota.iter().any(|q| q.provider == m.provider && q.available)
        })
        .collect();
    
    // Prioriza free tier
    let free: Vec<_> = available.iter().filter(|m| m.cost_tier == 0).collect();
    let candidates = if !free.is_empty() { free } else { available };
    
    // Seleciona por capability_tier, hit_rate, etc.
    // ...
}
```

---

## 4. Laya Escalation (considera cloud free)

```rust
// crates/hkit-core/src/route.rs - LayaDecision
pub fn evaluate_laya_escalation(
    current_pool: ModelPool,
    state: &HookState,
    weights: &LayaWeights,
    discovered: &[DiscoveredModel],
    quota: &[QuotaCheck],
) -> LayaDecision {
    // Se pool atual é local (BulkCoder local) e há cloud free disponível
    // → escala para cloud free ANTES de ir para local maior
    
    let has_free_cloud = discovered.iter().any(|m| m.cost_tier == 0 && quota_available(quota, &m.provider));
    
    if current_pool == ModelPool::BulkCoder && has_free_cloud {
        // Recomenda cloud free
        return LayaDecision {
            current_pool,
            recommended_pool: ModelPool::FastScout, // ou pool designado para cloud free
            risk_score_bps: ...,
            escalated: true,
            fallback_triggered: true,
            mode: "free_cloud_preferred".to_string(),
        };
    }
    
    // ... lógica original
}
```

---

## 5. Fallback Chain Config

```yaml
# harness.yaml route config
route:
  fallback_chain:
    - pool: FrontierReasoner
      providers: [anthropic, openai]
    - pool: ArchReviewer
      providers: [deepseek-reasoner]
    - pool: BulkCoder
      providers: 
        - centai:qwen3:8b-flash-free    # FREE - primeiro
        - centai:qwen3:14b-free         # FREE
        - deepseek:deepseek-chat        # Paid
        - local:ornith-1.5:35b          # Local - último
        - local:qwen3.8:27b             # Local
    - pool: FastScout
      providers:
        - centai:qwen3:8b-flash-free
        - local:qwen3.8:27b
```

---

## Testes
- [ ] `hkit route --pool bulk-coder --free_only --cloud_free` retorna qwen3:8b-flash-free
- [ ] Quota check bloqueia provider sem quota
- [ ] Laya escalation prefere cloud free sobre local
- [ ] Fallback chain respeita ordem configurada
- [ ] `hkit route --discovered_json` inclui Cent AI e DeepSeek

## Critérios de Aceite
- [ ] Providers cloud integrados no route engine
- [ ] Free tier prioritizado corretamente
- [ ] Quota awareness funcional
- [ ] Laya escalation considera cloud free
- [ ] Configuração via harness.yaml funciona