//! Pure feature-mode helpers for SPEC-H38 (Sans-IO, no env, no IO).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Shadow,
    #[default]
    Deny,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Shadow => "shadow",
            Mode::Deny => "deny",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Safety,
    CompletionProof,
    AntiLoop,
    SdlcDiscipline,
    CodeQuality,
    ContextEconomy,
    Routing,
    OfflineTools,
}

impl Group {
    pub fn as_str(self) -> &'static str {
        match self {
            Group::Safety => "safety",
            Group::CompletionProof => "completion_proof",
            Group::AntiLoop => "anti_loop",
            Group::SdlcDiscipline => "sdlc_discipline",
            Group::CodeQuality => "code_quality",
            Group::ContextEconomy => "context_economy",
            Group::Routing => "routing",
            Group::OfflineTools => "offline_tools",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureModes {
    #[serde(default)]
    pub completion_proof: Mode,
    #[serde(default)]
    pub anti_loop: Mode,
    #[serde(default)]
    pub sdlc_discipline: Mode,
    #[serde(default)]
    pub code_quality: Mode,
    #[serde(default)]
    pub context_economy: Mode,
}

impl FeatureModes {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

pub fn mode(modes: &FeatureModes, group: Group) -> Mode {
    match group {
        Group::Safety | Group::Routing | Group::OfflineTools => Mode::Deny,
        Group::CompletionProof => modes.completion_proof,
        Group::AntiLoop => modes.anti_loop,
        Group::SdlcDiscipline => modes.sdlc_discipline,
        Group::CodeQuality => modes.code_quality,
        Group::ContextEconomy => modes.context_economy,
    }
}

pub fn rule_mode(modes: &FeatureModes, rule_id: &str) -> Mode {
    mode(modes, group_for_rule(rule_id))
}

#[derive(Deserialize)]
struct CatalogRaw {
    #[serde(default)]
    derived_prefixes: HashMap<String, String>,
    #[serde(default)]
    features: Vec<FeatureRaw>,
}

#[derive(Deserialize)]
struct FeatureRaw {
    #[serde(default)]
    group: String,
    #[serde(default)]
    rule_ids: Vec<String>,
}

struct Catalog {
    map: HashMap<String, Group>,
    derived: HashMap<String, String>,
}

fn parse_group(s: &str) -> Option<Group> {
    match s {
        "safety" => Some(Group::Safety),
        "completion_proof" => Some(Group::CompletionProof),
        "anti_loop" => Some(Group::AntiLoop),
        "sdlc_discipline" => Some(Group::SdlcDiscipline),
        "code_quality" => Some(Group::CodeQuality),
        "context_economy" => Some(Group::ContextEconomy),
        "routing" => Some(Group::Routing),
        "offline_tools" => Some(Group::OfflineTools),
        _ => None,
    }
}

fn parse_catalog() -> Catalog {
    let raw = include_str!("feature_catalog.json");
    let parsed: Result<CatalogRaw, _> = serde_json::from_str(raw);
    match parsed {
        Ok(c) => {
            let mut map = HashMap::new();
            for f in c.features {
                if let Some(g) = parse_group(&f.group) {
                    for rid in f.rule_ids {
                        map.insert(rid, g);
                    }
                }
            }
            Catalog {
                map,
                derived: c.derived_prefixes,
            }
        }
        Err(_) => Catalog {
            map: HashMap::new(),
            derived: HashMap::new(),
        },
    }
}

static CATALOG: OnceLock<Catalog> = OnceLock::new();

pub fn group_for_rule(rule_id: &str) -> Group {
    let cat = CATALOG.get_or_init(parse_catalog);
    if let Some(g) = cat.map.get(rule_id) {
        return *g;
    }
    for (prefix, repl) in &cat.derived {
        if let Some(rest) = rule_id.strip_prefix(prefix.as_str()) {
            let new_id = format!("{}{}", repl, rest);
            if let Some(g) = cat.map.get(&new_id) {
                return *g;
            }
        }
    }
    Group::Safety
}

pub fn effective(modes: &FeatureModes) -> BTreeMap<&'static str, Mode> {
    let mut m = BTreeMap::new();
    m.insert("completion_proof", modes.completion_proof);
    m.insert("anti_loop", modes.anti_loop);
    m.insert("sdlc_discipline", modes.sdlc_discipline);
    m.insert("code_quality", modes.code_quality);
    m.insert("context_economy", modes.context_economy);
    m
}

/// Short blake3 of the effective modes plus the caller-read env overrides (Sans-IO).
pub fn profile_hash(modes: &FeatureModes, env: &[(&str, Option<&str>)]) -> String {
    let modes_part: Vec<String> = effective(modes)
        .iter()
        .map(|(g, m)| format!("{g}={}", m.as_str()))
        .collect();
    let mut sorted = env.to_vec();
    sorted.sort_by_key(|(name, _)| *name);
    let env_part: Vec<String> = sorted
        .iter()
        .map(|(name, v)| format!("{name}={}", v.unwrap_or("-")))
        .collect();
    let canonical = format!("{}|{}", modes_part.join(";"), env_part.join(";"));
    blake3::hash(canonical.as_bytes()).to_hex()[..16].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog_ids() -> Vec<String> {
        let raw = include_str!("feature_catalog.json");
        let mut ids = Vec::new();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
            if let Some(features) = v.get("features").and_then(|x| x.as_array()) {
                for f in features {
                    if let Some(rules) = f.get("rule_ids").and_then(|x| x.as_array()) {
                        for r in rules {
                            if let Some(s) = r.as_str() {
                                ids.push(s.to_string());
                            }
                        }
                    }
                }
            }
        }
        ids
    }

    #[test]
    fn groups() {
        assert_eq!(
            group_for_rule("HG-COMMIT-STALE-TREE"),
            Group::CompletionProof
        );
        assert_eq!(group_for_rule("HG-DONE-NO-RECEIPT"), Group::CompletionProof);
        assert_eq!(group_for_rule("HG-STOP-TAMPERED-RECEIPT"), Group::Safety);
        assert_eq!(group_for_rule("HG-NOT-A-RULE"), Group::Safety);
        assert_eq!(group_for_rule("HG-DONE-NOT-A-RULE"), Group::Safety);
        assert_eq!(group_for_rule("HG-LOOP-READ-3X"), Group::AntiLoop);
        assert_eq!(group_for_rule("HG-POST-COMPACT"), Group::ContextEconomy);
    }

    #[test]
    fn safety_always_deny() {
        let all_off = FeatureModes {
            completion_proof: Mode::Off,
            anti_loop: Mode::Off,
            sdlc_discipline: Mode::Off,
            code_quality: Mode::Off,
            context_economy: Mode::Off,
        };
        assert_eq!(mode(&all_off, Group::Safety), Mode::Deny);
    }

    #[test]
    fn property_safety_rules_always_deny() {
        let ids = catalog_ids();
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        let mut seed: u64 = 42;
        let mut lcg = || {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            seed
        };
        let pick_mode = |x: u64| -> Mode {
            match x % 3 {
                0 => Mode::Off,
                1 => Mode::Shadow,
                _ => Mode::Deny,
            }
        };
        for _ in 0..64 {
            let idx = (lcg() as usize) % n;
            let id = &ids[idx];
            let cp = pick_mode(lcg());
            let al = pick_mode(lcg());
            let sd = pick_mode(lcg());
            let cq = pick_mode(lcg());
            let ce = pick_mode(lcg());
            let modes = FeatureModes {
                completion_proof: cp,
                anti_loop: al,
                sdlc_discipline: sd,
                code_quality: cq,
                context_economy: ce,
            };
            let expected = match group_for_rule(id) {
                Group::Safety => Mode::Deny,
                Group::CompletionProof => cp,
                Group::AntiLoop => al,
                Group::SdlcDiscipline => sd,
                Group::CodeQuality => cq,
                Group::ContextEconomy => ce,
                Group::Routing | Group::OfflineTools => Mode::Deny,
            };
            assert_eq!(rule_mode(&modes, id), expected);
        }
    }
}
