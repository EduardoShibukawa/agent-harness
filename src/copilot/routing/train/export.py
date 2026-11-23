"""Train once (scikit-learn) and export everything inference needs to model.json (option A, ADR-007).

    make train-router        # = uv run --group train python -m src.copilot.routing.train.export

model.json is canonical JSON (sorted keys, no whitespace, coefficients rounded to 9 significant digits, no
timestamps), so two exports of the same train.csv + params are byte-identical; it records the sha256 of train.csv and
of the params, the scikit-learn version and the form-feature names (checked at load against forms.py).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

from src.copilot.routing.engine import MODEL_FORMAT, MODEL_PATH, MODEL_VERSION
from src.copilot.routing.forms import FORM_NAMES
from src.copilot.routing.train.router import PARAMS, TRAIN, Router, load_rows


def canonical(obj) -> str:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)


def _r(x: float) -> float:
    return float(f"{float(x):.9g}")


def vec_dump(v) -> dict:
    vocab: list[str] = [""] * len(v.vocabulary_)
    for term, i in v.vocabulary_.items():
        vocab[i] = term
    return {
        "analyzer": v.analyzer,
        "ngram_range": list(v.ngram_range),
        "token_pattern": v.token_pattern,
        "lowercase": v.lowercase,
        "sublinear_tf": v.sublinear_tf,
        "norm": v.norm,
        "vocab": vocab,
        "idf": [_r(x) for x in v.idf_],
    }


def clf_dump(c) -> dict:
    return {
        "classes": [str(x) for x in c.classes_],
        "coef": [[_r(x) for x in row] for row in c.coef_],
        "intercept": [_r(x) for x in c.intercept_],
    }


def build(train: Path = TRAIN, params: dict | None = None) -> dict:
    import sklearn

    p = {**PARAMS, **(params or {})}
    router = Router(p).fit(load_rows(train))
    head = {
        "word": vec_dump(router.feats.word),
        "char": vec_dump(router.feats.char),
        "form_w": router.feats.form_w,
        "act": clf_dump(router.act_clf),
        "topic": clf_dump(router.topic_clf),
    }
    return {
        "format": MODEL_FORMAT,
        "version": MODEL_VERSION,
        "sklearn_version": sklearn.__version__,
        "train_sha256": hashlib.sha256(Path(train).read_bytes()).hexdigest(),
        "params": p,
        "params_sha256": hashlib.sha256(canonical(p).encode()).hexdigest(),
        "form_names": FORM_NAMES,
        "head": head,
    }


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    ap.add_argument("--out", default=str(MODEL_PATH))
    a = ap.parse_args(argv)
    text = canonical(build())
    Path(a.out).write_text(text, encoding="utf-8")
    print(
        f"{a.out}: {len(text.encode()) / 1e6:.2f} MB, sha256 {hashlib.sha256(text.encode()).hexdigest()[:16]}",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
