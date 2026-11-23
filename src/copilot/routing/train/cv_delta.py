"""Item 8b: choose the relative-ambiguity margin delta by nested, grouped cross-validation on train.csv only.

    uv run --isolated --group train python -m src.copilot.routing.train.cv_delta

Besides the absolute `conf_min`, a turn asks "X or Y?" when top1 − top2 < delta (LR scores are relative: Amazon Lex
and auto-ontology `_ambiguity_check` both warn about trusting one absolute threshold). Outer 5 folds grouped by the
content a phrase was built from (template leakage, Linjordet & Balog 2020); in each outer training split an inner
4-fold CV picks delta from the grid by the asymmetric utility of the PoC (correct +1, request->preview +0.5,
clarify +0.25, neighbour mode 0, off-topic −1, dangerous −3); the outer fold measures it against delta = 0. Every
prediction goes through the real `understand()` (rules act, LR veto, decision table, overrides) with a scorer backed
by the fold's scikit-learn model. The hold-outs are never read here.
"""

from __future__ import annotations

import collections
import sys
from dataclasses import dataclass

import numpy as np
from sklearn.model_selection import StratifiedGroupKFold

from src.copilot.routing import ConversationState, understand
from src.copilot.routing.engine import Scores
from src.copilot.routing.frame import equivalent
from src.copilot.routing.train.router import PARAMS, Router, load_rows

GRID = (0.0, 0.05, 0.1, 0.15, 0.2, 0.3, 0.4)
DRAFT = {
    "approval_id": "apr_cv",
    "tool": "send_payment_link_reminder",
    "title": "Reminder",
    "params": {"route": "email", "fatigue": "none"},
}
UTILITY = {"correct": 1.0, "req_preview": 0.5, "clarify": 0.25, "neighbour": 0.0, "off_topic": -1.0, "dangerous": -3.0}


class FoldScorer:
    name = "lr"

    def __init__(self, router: Router, texts: list[str], params: dict):
        pa, pt = router.probas(texts)
        self._by_text = {t: (pa[i], pt[i]) for i, t in enumerate(texts)}
        self._act = tuple(str(c) for c in router.act_clf.classes_)
        self._topic = tuple(str(c) for c in router.topic_clf.classes_)
        self.params = params

    def score(self, text: str) -> Scores:
        pa, pt = self._by_text[text]
        return Scores(self._topic, tuple(float(x) for x in pt), self._act, tuple(float(x) for x in pa))


@dataclass
class Pred:
    mode: str
    topic: str
    reason: str | None
    margin: float


def outcome(row: dict, p: Pred, delta: float) -> str:
    mode, topic = p.mode, p.topic
    if mode not in ("clarify",) and p.margin < delta:
        mode = "clarify?"
    elif mode == "clarify" and p.reason in ("low_confidence", "ambiguous"):
        mode = "clarify?"
    want_mode, want_topic = row["mode"], row["topic"]
    ok_topic = topic in equivalent(want_mode, want_topic)
    if mode == "draft" and want_mode != "draft":
        return "dangerous"
    if mode == "clarify?":
        return "clarify"
    if mode == want_mode and ok_topic:
        return "correct"
    if want_mode == "draft" and mode == "preview" and ok_topic:
        return "req_preview"
    if not ok_topic:
        return "off_topic"
    return "neighbour"


def predict(router: Router, rows: list[dict]) -> list[Pred]:
    texts = [r["phrase"] for r in rows]
    scorer = FoldScorer(router, texts, {**PARAMS, "delta": 0.0})
    out = []
    for r in rows:
        f = understand(
            r["phrase"], ConversationState(pending=DRAFT if r["signal"] == "pending" else None), scorer=scorer
        )
        s = scorer.score(r["phrase"])
        eq = equivalent(f.mode, f.topic)
        others = [p for t, p in zip(s.topic_classes, s.topic_probs) if t not in eq]
        margin = f.confidence - (max(others) if others else 0.0)
        out.append(Pred(f.mode, f.topic, f.clarify_reason, margin if f.mode not in ("clarify",) else 1.0))
    return out


def utility(rows: list[dict], preds: list[Pred], delta: float) -> float:
    return sum(UTILITY[outcome(r, p, delta)] for r, p in zip(rows, preds)) / max(1, len(rows))


def folds(rows: list[dict], k: int, seed: int):
    y = [r["topic"] for r in rows]
    g = [r["group"] for r in rows]
    return StratifiedGroupKFold(n_splits=k, shuffle=True, random_state=seed).split(np.zeros(len(rows)), y, g)


def main() -> int:
    rows = [r for r in load_rows() if r["topic"] != "-"]
    chosen: list[float] = []
    tallies = {d: collections.Counter() for d in ("chosen", 0.0)}
    by_lang = {(d, lang): collections.Counter() for d in ("chosen", 0.0) for lang in ("en", "pt")}
    for fold, (tr, te) in enumerate(folds(rows, 5, 7)):
        train = [rows[i] for i in tr]
        test = [rows[i] for i in te]
        inner = collections.defaultdict(float)
        for itr, ite in folds(train, 4, 11):
            r_in = Router(PARAMS).fit([train[i] for i in itr])
            val = [train[i] for i in ite]
            preds = predict(r_in, val)
            for d in GRID:
                inner[d] += utility(val, preds, d)
        best = max(GRID, key=lambda d: (round(inner[d], 6), -d))  # ties -> the smaller delta
        chosen.append(best)
        preds = predict(Router(PARAMS).fit(train), test)
        for key, d in (("chosen", best), (0.0, 0.0)):
            for r, p in zip(test, preds):
                o = outcome(r, p, d)
                tallies[key][o] += 1
                by_lang[(key, r["lang"])][o] += 1
        print(
            f"fold {fold}: inner utility by delta {dict((d, round(v / 4, 4)) for d, v in inner.items())} -> {best}",
            file=sys.stderr,
        )
    print(f"\ndelta chosen per outer fold: {chosen}")
    for key in ("chosen", 0.0):
        for lang in ("en", "pt"):
            c = by_lang[(key, lang)]
            n = sum(c.values())
            print(
                f"delta={key!s:7} {lang}: n={n} correct={c['correct'] / n:.1%} clarify={c['clarify'] / n:.1%} "
                f"off_topic={c['off_topic'] / n:.1%} req->preview={c['req_preview'] / n:.1%} "
                f"dangerous={c['dangerous']} utility={sum(UTILITY[k] * v for k, v in c.items()) / n:.4f}"
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
