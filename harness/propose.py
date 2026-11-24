#!/usr/bin/env python3
"""Candidate proposal for self-improvement loop.

Calls an LLM (via opencode) to generate candidate prompts/configs
based on failure patterns, current config, and golden traces.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

DEFAULT_MODEL = "cent-ai/hy4-flash-free"


@dataclass
class Candidate:
    """A proposed improvement candidate."""

    id: str
    type: str  # "prompt" | "config" | "strategy"
    description: str
    changes: dict[str, Any]  # diff to apply
    expected_improvement: dict[str, float]  # metric -> expected delta %
    created_at: str
    model_used: str


def build_propose_prompt(
    failure_patterns: list[dict[str, Any]],
    current_config: dict[str, Any],
    golden_traces: list[dict[str, Any]],
) -> str:
    """Build the prompt for the LLM to generate candidates."""

    patterns_json = json.dumps(failure_patterns, indent=2)
    config_json = json.dumps(current_config, indent=2)
    golden_json = json.dumps(golden_traces, indent=2)

    return f"""You are an expert at optimizing AI agent prompts and configurations.

Analyze the failure patterns below and propose up to 3 concrete candidates for improvement.

## Failure Patterns Detected
{patterns_json}

## Current Agent Configuration
{config_json}

## Golden Traces (Successful Baseline)
{golden_json}

## Instructions
Generate a JSON array of candidate objects. Each candidate must have:
- id: unique identifier (e.g., "cand_20241122_001")
- type: "prompt" | "config" | "strategy"
- description: human-readable description of the change
- changes: JSON object with the actual diff to apply (keys depend on type)
- expected_improvement: JSON object mapping metric names to expected delta percentages (e.g., {{"success_rate": 5.0, "tokens_total": -15.0, "deny_rate": -25.0}})

## Candidate Types

### "prompt" - Modify system prompt or instructions
Changes keys:
- system_prompt_additions: string to append to system prompt
- system_prompt_replacements: {{"old_text": "new_text"}} for targeted replacements
- tool_instructions: string with additional tool usage guidance
- few_shot_examples: list of {{"input": "...", "output": "..."}} examples

### "config" - Modify agent configuration (harness.yaml, model params)
Changes keys:
- model_temperature: float
- model_max_tokens: int
- routing_overrides: dict for model routing changes
- hook_thresholds: dict for hook sensitivity

### "strategy" - Change execution strategy
Changes keys:
- max_tool_calls_per_turn: int
- enable_parallel_tools: bool
- context_window_limit: int
- retry_policy: dict

## Output Format
Return ONLY a JSON array. No markdown, no explanations.

Example:
[
  {{
    "id": "cand_20241122_001",
    "type": "prompt",
    "description": "Add explicit tool argument validation guidance to reduce deny_rate",
    "changes": {{
      "tool_instructions": "Always validate tool arguments against the schema before calling. Required fields: ..."
    }},
    "expected_improvement": {{"deny_rate": -30.0, "tool_call_success_rate": 10.0}}
  }},
  {{
    "id": "cand_20241122_002",
    "type": "config",
    "description": "Lower temperature for more deterministic tool calls",
    "changes": {{"model_temperature": 0.1}},
    "expected_improvement": {{"tool_call_success_rate": 15.0, "tokens_total": -5.0}}
  }}
]"""


def call_opencode_model(prompt: str, model: str = DEFAULT_MODEL) -> str:
    """Call opencode with the given prompt and model, return the final text response.

    The binary and wrapping behaviour are configurable so tests can inject a fake
    ``opencode`` and so the host shim's trace-wrapping can be disabled:
    ``HKIT_OPENCODE_BIN`` selects the binary and ``HKIT_NO_WRAP=1`` sets
    ``ORCA_AGENT_SESSION_ID=''`` on the child to skip trace seeding.
    """
    opencode_bin = os.environ.get("HKIT_OPENCODE_BIN", "opencode").strip() or "opencode"
    # Use --format json for structured output, --archived to avoid polluting the
    # session list, --auto to auto-approve permissions, --print for one-shot output.
    cmd = [
        opencode_bin,
        "run",
        "--model",
        model,
        "--format",
        "json",
        "--archived",
        "--auto",
        "--print",
        prompt,
    ]
    env = os.environ.copy()
    if os.environ.get("HKIT_NO_WRAP") == "1":
        env["ORCA_AGENT_SESSION_ID"] = ""
    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=120, env=env)
        if result.returncode != 0:
            raise RuntimeError(f"opencode failed (exit {result.returncode}): {result.stderr}")
        # Parse JSONL output - extract text from the assistant message parts
        return parse_opencode_jsonl_output(result.stdout)
    except subprocess.TimeoutExpired as e:
        raise RuntimeError("opencode call timed out after 120s") from e
    except FileNotFoundError as e:
        raise RuntimeError(f"opencode not found in PATH: {opencode_bin}") from e


def parse_opencode_jsonl_output(output: str) -> str:
    """Parse opencode ``run --format json`` JSONL output into final text.

    Two wire formats are handled:

    * v1: ``{"type":"text","part":{"text":"..."}}`` streamed parts.
    * v2: assistant message records with ``parts`` where each part is either
      ``{"type":"text","text":"..."}`` or ``{"text":"..."}``. Reasoning parts
      are ignored; only text is returned.
    """
    text_parts: list[str] = []
    for line in output.strip().split("\n"):
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            # Not a JSON line, might be the final response (handled as fallback).
            continue
        if not isinstance(event, dict):
            continue
        if event.get("type") == "text":
            part = event.get("part", {})
            if isinstance(part, dict) and isinstance(part.get("text"), str):
                text_parts.append(part["text"])
            elif isinstance(event.get("text"), str):
                text_parts.append(event["text"])
        elif event.get("role") == "assistant" or "parts" in event:
            for part in event.get("parts", []):
                if isinstance(part, dict) and part.get("type") in ("text", None):
                    text = part.get("text")
                    if isinstance(text, str):
                        text_parts.append(text)

    if text_parts:
        return "\n".join(text_parts)

    # Fallback: return last line if it looks like a JSON payload.
    for line in reversed(output.strip().split("\n")):
        line = line.strip()
        if line.startswith(("{", "[")):
            return line
    return output.strip()


def parse_candidates_response(response: str, model: str) -> list[Candidate]:
    """Parse the JSON response from the model into Candidate objects."""
    try:
        # Try to extract JSON array from response
        response = response.strip()
        # Find first [ and last ]
        start = response.find("[")
        end = response.rfind("]")
        if start == -1 or end == -1:
            raise ValueError("No JSON array found in response")
        json_str = response[start : end + 1]
        data = json.loads(json_str)
    except (json.JSONDecodeError, ValueError) as e:
        raise RuntimeError(f"Failed to parse candidates JSON: {e}\nResponse: {response[:500]}") from e

    if not isinstance(data, list):
        raise RuntimeError(f"Expected JSON array, got {type(data)}")

    candidates = []
    for item in data:
        if not isinstance(item, dict):
            continue
        try:
            cand = Candidate(
                id=item.get("id", f"cand_{datetime.now(timezone.utc).strftime('%Y%m%d_%H%M%S')}"),
                type=item.get("type", "prompt"),
                description=item.get("description", ""),
                changes=item.get("changes", {}),
                expected_improvement=item.get("expected_improvement", {}),
                created_at=datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
                model_used=model,
            )
            candidates.append(cand)
        except Exception as e:
            print(f"[propose] Warning: failed to parse candidate: {e}", file=sys.stderr)
    return candidates


def propose_candidates(
    failure_patterns: list[Any],
    current_config: dict[str, Any],
    golden_traces: list[dict[str, Any]],
    model: str = DEFAULT_MODEL,
    max_candidates: int = 3,
) -> list[Candidate]:
    """Generate improvement candidates by calling the LLM via opencode.

    Args:
        failure_patterns: List of FailurePattern objects (from diagnose.py)
        current_config: Current agent configuration dict
        golden_traces: List of golden trace expected_metrics dicts
        model: Model identifier for opencode
        max_candidates: Maximum number of candidates to return

    Returns:
        List of Candidate objects (up to max_candidates)
    """
    # Convert FailurePattern objects to dicts if needed
    patterns_data = []
    for fp in failure_patterns:
        if hasattr(fp, "__dataclass_fields__"):
            patterns_data.append(
                {
                    "pattern_type": fp.pattern_type,
                    "severity": fp.severity,
                    "affected_run_ids": fp.affected_run_ids,
                    "suggested_focus": fp.suggested_focus,
                    "metric_values": fp.metric_values,
                }
            )
        elif isinstance(fp, dict):
            patterns_data.append(fp)
        else:
            patterns_data.append(fp.__dict__)

    prompt = build_propose_prompt(patterns_data, current_config, golden_traces)

    print(f"[propose] Calling {model} to generate candidates...")
    response = call_opencode_model(prompt, model)

    candidates = parse_candidates_response(response, model)
    candidates = candidates[:max_candidates]

    print(f"[propose] Generated {len(candidates)} candidates:")
    for c in candidates:
        print(f"  - {c.id}: {c.type} - {c.description}")

    return candidates


def save_candidates(candidates: list[Candidate], output_path: Path) -> None:
    """Save candidates to JSON file."""
    output_path.parent.mkdir(parents=True, exist_ok=True)
    with output_path.open("w", encoding="utf-8") as f:
        json.dump([asdict(c) for c in candidates], f, indent=2)


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description="Generate improvement candidates via LLM")
    parser.add_argument("--failure-patterns", type=Path, required=True, help="Failure patterns JSON")
    parser.add_argument("--config", type=Path, help="Current config JSON (optional)")
    parser.add_argument("--golden", type=Path, help="Golden traces directory (optional)")
    parser.add_argument("--model", default=DEFAULT_MODEL, help="Model to use")
    parser.add_argument("--max-candidates", type=int, default=3, help="Max candidates to generate")
    parser.add_argument("--output", type=Path, help="Write candidates to this path")
    args = parser.parse_args()

    with args.failure_patterns.open(encoding="utf-8") as f:
        failure_patterns = json.load(f)

    current_config = {}
    if args.config and args.config.is_file():
        with args.config.open(encoding="utf-8") as f:
            current_config = json.load(f)

    golden_traces = []
    if args.golden and args.golden.is_dir():
        for golden_path in args.golden.iterdir():
            if golden_path.is_dir():
                expected_path = golden_path / "expected_metrics.json"
                if expected_path.is_file():
                    with expected_path.open(encoding="utf-8") as f:
                        data = json.load(f)
                        data["golden_name"] = golden_path.name
                        golden_traces.append(data)

    candidates = propose_candidates(
        failure_patterns=failure_patterns,
        current_config=current_config,
        golden_traces=golden_traces,
        model=args.model,
        max_candidates=args.max_candidates,
    )

    if args.output:
        save_candidates(candidates, args.output)
        print(f"Wrote {len(candidates)} candidates to {args.output}")
    else:
        for c in candidates:
            print(json.dumps(asdict(c), indent=2))

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
