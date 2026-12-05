"""Verificador determinístico do experimento: roda um comando e checa `expect`.

Uso: python checker.py <spec.json>
O spec contém `command` (shell), `cwd` e `expect` (strings que devem aparecer
no stdout combinado). Exit 0 se todas as esperadas aparecem, 1 caso contrário.
A saída nunca é redacionada aqui — a redaction é responsabilidade do Gauntlet.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path


def main() -> int:
    spec = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    proc = subprocess.run(
        spec["command"],
        shell=True,
        cwd=spec["cwd"],
        capture_output=True,
        text=True,
        check=False,
    )
    output = (proc.stdout or "") + (proc.stderr or "")
    missing = [token for token in spec["expect"] if token not in output]
    if proc.returncode != 0 or missing:
        print(output.strip())
        if missing:
            print(f"FALTOU: {missing}")
        return 1
    print("checks verdes; API_KEY=" + "ghp_" + "fake_gauntlet_secret_456")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
