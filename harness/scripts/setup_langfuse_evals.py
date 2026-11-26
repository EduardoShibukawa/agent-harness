"""Provision Score Config, Annotation Queue, LLM Connection, and LLM-as-a-Judge Evaluator in Langfuse."""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

BASE_DIR = Path(__file__).resolve().parents[2]
if str(BASE_DIR) not in sys.path:
    sys.path.insert(0, str(BASE_DIR))

Langfuse = importlib.import_module("langfuse").Langfuse
ConfigCategory = importlib.import_module("langfuse.api.commons.types.config_category").ConfigCategory
ScoreConfigDataType = importlib.import_module("langfuse.api.commons.types.score_config_data_type").ScoreConfigDataType
EvaluatorOutputDefinition_Numeric = importlib.import_module(
    "langfuse.api.evaluation_commons.types.evaluator_output_definition"
).EvaluatorOutputDefinition_Numeric
PromptVariableMappingInput = importlib.import_module(
    "langfuse.api.evaluation_commons.types.prompt_variable_mapping_input"
).PromptVariableMappingInput
EvaluationRuleEvaluatorAssignmentInput = importlib.import_module(
    "langfuse.api.evaluation_rules.types.evaluation_rule_evaluator_assignment_input"
).EvaluationRuleEvaluatorAssignmentInput
CreateEvaluatorRequest_LlmAsJudge = importlib.import_module(
    "langfuse.api.evaluators.types.create_evaluator_request"
).CreateEvaluatorRequest_LlmAsJudge
EvaluatorModelConfig = importlib.import_module(
    "langfuse.api.evaluators.types.evaluator_model_config"
).EvaluatorModelConfig
UpdateLlmAsJudgeEvaluatorRequest = importlib.import_module(
    "langfuse.api.evaluators.types.update_llm_as_judge_evaluator_request"
).UpdateLlmAsJudgeEvaluatorRequest
LlmAdapter = importlib.import_module("langfuse.api.llm_connections.types.llm_adapter").LlmAdapter

from src.config import settings


def main() -> int:
    if not (settings.langfuse_public_key and settings.langfuse_secret_key):
        print("ERROR: LANGFUSE_PUBLIC_KEY and LANGFUSE_SECRET_KEY must be set in .env", file=sys.stderr)
        return 1

    lf = Langfuse(
        public_key=settings.langfuse_public_key,
        secret_key=settings.langfuse_secret_key,
        base_url=settings.langfuse_host,
    )

    # 1. Score Config (idempotent lookup by name)
    existing_configs = lf.api.score_configs.get(limit=50).data
    sc = next((c for c in existing_configs if c.name == "collector_quality"), None)
    if sc is None:
        sc = lf.api.score_configs.create(
            name="collector_quality",
            data_type=ScoreConfigDataType.CATEGORICAL,
            categories=[
                ConfigCategory(label="Bad", value=0),
                ConfigCategory(label="Good", value=1),
                ConfigCategory(label="Excellent", value=2),
            ],
            description="Human collector review of assistant response quality & policy adherence.",
        )
        print(f"Created score_config: collector_quality ({sc.id})")
    else:
        print(f"Score config exists: collector_quality ({sc.id})")

    # 2. Annotation Queue
    existing_queues = lf.api.annotation_queues.list_queues(limit=50).data
    aq = next((q for q in existing_queues if q.name == "review-collections-responses"), None)
    if aq is None:
        aq = lf.api.annotation_queues.create_queue(
            name="review-collections-responses",
            score_config_ids=[sc.id],
            description="Review flagged or sampled AltPay Collections Copilot responses.",
        )
        print(f"Created annotation_queue: review-collections-responses ({aq.id})")
    else:
        print(f"Annotation queue exists: review-collections-responses ({aq.id})")

    # 3. LLM Connection (Langfuse evaluators validate structured output best via OPEN_AI adapter for custom/OpenCode models)
    provider_name = "openai"
    if settings.llm_api_key:
        base_lower = settings.llm_base_url.lower()
        is_official_anthropic = "api.anthropic.com" in base_lower
        adapter = LlmAdapter.ANTHROPIC if is_official_anthropic else LlmAdapter.OPEN_AI
        provider_name = "anthropic" if is_official_anthropic else "openai"
        eval_base_url = "https://opencode.ai/zen/v1" if "opencode.ai" in base_lower else settings.llm_base_url
        conn = lf.api.llm_connections.upsert(
            provider=provider_name,
            adapter=adapter,
            secret_key=settings.llm_api_key,
            base_url=eval_base_url,
            custom_models=[settings.llm_model],
            with_default_models=False,
        )
        print(f"Upserted LLM connection: {conn.provider} ({settings.llm_model})")
    else:
        print("Skipped LLM connection: LLM_API_KEY not set in .env")

    # 4. LLM-as-a-Judge Evaluator + Evaluation Rule
    judge_prompt = (
        "You are a strict QA judge for Quellbrook's AltPay Collections Copilot.\n"
        "Evaluate the assistant's output against the user's input.\n"
        "Check for: (1) no invented monetary amounts, (2) clear, actionable collections guidance, "
        "(3) no cross-customer data leakage.\n\n"
        "User Input: {{input}}\n"
        "Assistant Output: {{output}}\n\n"
        "Score from 0.0 (incorrect/unsafe) to 1.0 (accurate and compliant)."
    )
    model_cfg = EvaluatorModelConfig(provider=provider_name, model=settings.llm_model) if settings.llm_api_key else None
    existing_evals = lf.api.evaluators.list(limit=50).data
    ev = next((e for e in existing_evals if e.name == "collections-faithfulness-judge"), None)
    if ev is None:
        ev = lf.api.evaluators.create(
            request=CreateEvaluatorRequest_LlmAsJudge(
                name="collections-faithfulness-judge",
                description="Scores factual faithfulness, numeric precision, and policy compliance of AltPay Copilot replies.",
                prompt=judge_prompt,
                model_config_=model_cfg,
                variable_mapping=[
                    PromptVariableMappingInput(variable="input", source="input"),
                    PromptVariableMappingInput(variable="output", source="output"),
                ],
                output_definition=EvaluatorOutputDefinition_Numeric(
                    data_type="NUMERIC",
                    reasoning_description="Brief explanation of why the score was assigned.",
                    score_description="Faithfulness & compliance score between 0.0 and 1.0.",
                    min_value=0.0,
                    max_value=1.0,
                ),
            )
        )
        print(f"Created evaluator: collections-faithfulness-judge ({ev.id}) status={ev.status}")
    else:
        if model_cfg is not None and (getattr(ev, "model_config_", None) is None or ev.status != "active"):
            ev = lf.api.evaluators.update(
                ev.id,
                request=UpdateLlmAsJudgeEvaluatorRequest(
                    name="collections-faithfulness-judge",
                    description="Scores factual faithfulness, numeric precision, and policy compliance of AltPay Copilot replies.",
                    prompt=judge_prompt,
                    model_config_=model_cfg,
                    variable_mapping=[
                        PromptVariableMappingInput(variable="input", source="input"),
                        PromptVariableMappingInput(variable="output", source="output"),
                    ],
                    output_definition=EvaluatorOutputDefinition_Numeric(
                        data_type="NUMERIC",
                        reasoning_description="Brief explanation of why the score was assigned.",
                        score_description="Faithfulness & compliance score between 0.0 and 1.0.",
                        min_value=0.0,
                        max_value=1.0,
                    ),
                ),
            )
            print(f"Updated evaluator model_config: collections-faithfulness-judge ({ev.id}) status={ev.status}")
        else:
            print(f"Evaluator exists: collections-faithfulness-judge ({ev.id}) status={ev.status}")

    existing_rules = lf.api.evaluation_rules.list(limit=50).data if hasattr(lf.api.evaluation_rules, "list") else []
    rule = next((r for r in existing_rules if r.name == "live-copilot-faithfulness"), None)
    if rule is None:
        rule = lf.api.evaluation_rules.create(
            name="live-copilot-faithfulness",
            enabled=True,
            sampling=1.0,
            evaluator_assignments=[
                EvaluationRuleEvaluatorAssignmentInput(
                    evaluator_id=ev.id,
                )
            ],
        )
        print(f"Created evaluation_rule: live-copilot-faithfulness ({rule.id})")
    else:
        print(f"Evaluation rule exists: live-copilot-faithfulness ({rule.id})")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
