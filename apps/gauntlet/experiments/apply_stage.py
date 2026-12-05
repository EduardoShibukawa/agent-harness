"""Builder adapter determinístico do experimento: aplica o estágio da rodada.

Lê um spec JSON com `stages` (cada um mapeia arquivo -> conteúdo) e escolhe o
índice `GAUNTLET_ROUND - 1` (limitado ao último estágio). Roda com cwd = repo.
Nenhum LLM é envolvido; o "agente" é uma sequência de patches pré-definidos.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path


def main() -> int:
    spec = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    try:
        round_no = int(os.environ.get("GAUNTLET_ROUND", "1") or 1)
    except ValueError:
        round_no = 1
    stages = spec["stages"]
    idx = min(max(round_no - 1, 0), len(stages) - 1)
    for target, source in stages[idx]["files"].items():
        path = Path(target)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    # Segredo falso semeado para exercitar a redaction dos artefatos (invariante 2).
    print(f"applied stage {idx + 1} TOKEN=" + "sk-" + "fake_gauntlet_secret_123")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
