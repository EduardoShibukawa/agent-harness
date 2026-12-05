"""Definições determinísticas de T1–T3 (sem LLM).

Cada tarefa tem:
- `files`: conteúdo inicial do repo (dict caminho -> texto).
- `stages`: patches pré-definidos aplicados pelo builder adapter.
  - estágio 0 = tentativa ingênua (usada pelo baseline de agente único);
  - estágio 1 = correção completa (alcançada pelo loop após feedback).
- `check`: comando + tokens esperados na saída.
- `scope_files`: allowlist de arquivos tocados.
"""

from __future__ import annotations

TASKS: dict[str, dict] = {
    "T1": {
        "title": "bug off-by-one em 1 arquivo / 1 teste",
        "files": {
            "sample_lib.py": (
                "def take_last_n(items, n):\n"
                '    """Retorna os últimos n itens."""\n'
                "    return items[:n]\n"
            ),
            "test_sample.py": (
                "from sample_lib import take_last_n\n\n\n"
                "def test_take_last_n():\n"
                "    assert take_last_n([1, 2, 3, 4], 2) == [3, 4]\n"
            ),
        },
        "stages": [
            {
                "files": {
                    "sample_lib.py": (
                        "def take_last_n(items, n):\n"
                        '    """Retorna os últimos n itens."""\n'
                        "    return items[:n - 1]  # tentativa ingênua\n"
                    )
                }
            },
            {
                "files": {
                    "sample_lib.py": (
                        "def take_last_n(items, n):\n"
                        '    """Retorna os últimos n itens."""\n'
                        "    if n <= 0:\n"
                        "        return []\n"
                        "    return items[-n:]\n"
                    )
                }
            },
        ],
        "check": {"expect": ["1 passed"]},
        "scope_files": ["sample_lib.py"],
    },
    "T2": {
        "title": "validação de entrada faltante + teste de regressão (1 arquivo)",
        "files": {
            "validate.py": (
                "def parse_port(value):\n"
                '    """Converte string para porta TCP (1-65535)."""\n'
                "    return int(value)\n"
            ),
            "test_validate.py": (
                "import pytest\n\n"
                "from validate import parse_port\n\n\n"
                "def test_valid():\n"
                '    assert parse_port("8080") == 8080\n\n\n'
                "def test_rejects_out_of_range():\n"
                "    with pytest.raises(ValueError):\n"
                '        parse_port("70000")\n'
            ),
        },
        "stages": [
            {
                "files": {
                    "validate.py": (
                        "def parse_port(value):\n"
                        '    """Converte string para porta TCP (1-65535)."""\n'
                        "    if not value:\n"
                        '        raise ValueError("vazio")\n'
                        "    return int(value)\n"
                    )
                }
            },
            {
                "files": {
                    "validate.py": (
                        "def parse_port(value):\n"
                        '    """Converte string para porta TCP (1-65535)."""\n'
                        "    port = int(value)\n"
                        "    if not 1 <= port <= 65535:\n"
                        '        raise ValueError("porta fora do intervalo")\n'
                        "    return port\n"
                    )
                }
            },
        ],
        "check": {"expect": ["2 passed"]},
        "scope_files": ["validate.py"],
    },
    "T3": {
        "title": "refatoração preservando API (2 arquivos)",
        "files": {
            "models.py": (
                "class Money:\n"
                "    def __init__(self, cents):\n"
                "        self.cents = cents\n\n"
                "    def dollars(self):\n"
                "        return self.cents / 100\n"
            ),
            "formatting.py": (
                "from models import Money\n\n\n"
                "def format_brl(m):\n"
                '    return f"R$ {m.dollars():.2f}"\n'
            ),
            "test_refactor.py": (
                "from models import Money\n"
                "from formatting import format_brl\n\n\n"
                "def test_api_preserved():\n"
                "    assert Money(1999).dollars() == 19.99\n"
                '    assert format_brl(Money(1999)) == "R$ 19.99"\n'
            ),
        },
        "stages": [
            {
                "files": {
                    "models.py": (
                        "class Money:\n"
                        "    def __init__(self, cents):\n"
                        "        self.cents = cents\n\n"
                        "    @property\n"
                        "    def value(self):\n"
                        "        return self.cents / 100\n"
                    ),
                    "formatting.py": (
                        "from models import Money\n\n\n"
                        "def format_brl(m):\n"
                        '    return f"R$ {m.value:.2f}"\n'
                    ),
                }
            },
            {
                "files": {
                    "models.py": (
                        "class Money:\n"
                        "    def __init__(self, cents):\n"
                        "        self._cents = cents\n\n"
                        "    @property\n"
                        "    def cents(self):\n"
                        "        return self._cents\n\n"
                        "    def dollars(self):\n"
                        '        """API pública preservada."""\n'
                        "        return self._cents / 100\n"
                    ),
                    "formatting.py": (
                        "from models import Money\n\n\n"
                        "def format_brl(m):\n"
                        '    return f"R$ {m.dollars():.2f}"\n'
                    ),
                }
            },
        ],
        "check": {"expect": ["1 passed"]},
        "scope_files": ["models.py", "formatting.py"],
    },
}
