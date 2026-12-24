"""Check the prompts a fixture run saved: `check_prompts.py <out> <program.md>` (AH-I011-S02:AC-3)."""

import json
import re
import sys
from pathlib import Path


def main() -> None:
    out, contract = Path(sys.argv[1]), Path(sys.argv[2]).read_text()
    body = contract.split("\n---\n", 1)[1]
    marker = next(line for line in body.splitlines() if line.startswith("CONTRACT-MARKER-S02"))
    limits = {
        key: int(re.search(rf"^  {key}: (\d+)$", contract, re.M)[1])
        for key in ("max_context_tokens", "max_output_tokens")
    }
    cap = limits["max_context_tokens"] - limits["max_output_tokens"]

    prompts = {}
    for path in (out / "prompts").glob("*.json"):
        request = json.loads(path.read_text())
        (message,) = request["messages"]
        assert message["role"] == "user", path
        assert (request["temperature"], request["max_tokens"]) == (0, limits["max_output_tokens"]), path
        prompts[int(path.stem)] = message["content"]
    assert sorted(prompts) == [1, 2, 3, 4, 5, 6], sorted(prompts)

    for n, prompt in prompts.items():
        assert marker in prompt, f"prompt {n}: no contract marker"
        rows = [line for line in prompt.splitlines() if re.match(r"\d+\t", line)]
        assert len(rows) == min(n - 1, 15), f"prompt {n}: {len(rows)} ledger rows"
        assert -(-len(prompt.encode()) // 3) <= cap, f"prompt {n}: over the cap of {cap}"

    # Only iteration 1 is kept, so the run's final best tree is what it kept.
    kept = (out / "tree" / "target.txt").read_text()
    assert f"\n{kept}```" in prompts[2], "prompt 2 lacks the file iteration 1 kept"
    assert f"\n{kept}```" not in prompts[1], "prompt 1 already holds the kept file"


if __name__ == "__main__":
    main()
