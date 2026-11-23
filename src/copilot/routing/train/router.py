"""Trainer for the routing model (scikit-learn; dev-only, never imported at runtime).

TF-IDF word 1–3 + char_wb 2–5 n-grams + the form features of `forms.py` → two multinomial logistic-regression heads
(topic: every row; act: the mechanism/policy_misc rows), class-balanced. `export.py` writes what
inference needs to model.json; `engine.LRScorer` runs it in pure Python.
"""

from __future__ import annotations

import csv
from pathlib import Path

import numpy as np
from scipy.sparse import csr_matrix, hstack
from sklearn.feature_extraction.text import TfidfVectorizer
from sklearn.linear_model import LogisticRegression

from src.copilot.routing.forms import FORMS, form_vector, prep

HERE = Path(__file__).resolve().parent
TRAIN = HERE / "train.csv"

# Grouped nested CV on the training set: C=30, form weight 1, T_act 0.79, T_topic 0.70,
# conf_min 0.60, req_min 0.70 (only for an act decided by the learned head). delta: item 8b (see cv_delta.py).
PARAMS = {
    "C_act": 30.0,
    "C_topic": 30.0,
    "form_w": 1.0,
    "T_act": 0.79,
    "T_topic": 0.70,
    "req_min": 0.70,
    "conf_min": 0.60,
    "delta": 0.0,
    "act_source": "rules_veto",
}

WORD_PATTERN = r"(?u)\b[\w'-]+\b|\?"


def load_rows(path: Path = TRAIN) -> list[dict]:
    with open(path, newline="", encoding="utf-8") as f:
        return list(csv.DictReader(f))


class Features:
    def __init__(self, form_w: float = 1.0):
        self.word = TfidfVectorizer(
            analyzer="word", ngram_range=(1, 3), token_pattern=WORD_PATTERN, sublinear_tf=True, min_df=1
        )
        self.char = TfidfVectorizer(analyzer="char_wb", ngram_range=(2, 5), sublinear_tf=True, min_df=1)
        self.form_w = form_w

    def fit(self, texts):
        p = [prep(t) for t in texts]
        self.word.fit(p)
        self.char.fit(p)
        return self

    def transform(self, texts):
        p = [prep(t) for t in texts]
        forms = csr_matrix(
            np.array([form_vector(t, self.form_w) for t in texts], dtype=np.float64).reshape(len(texts), len(FORMS))
        )
        return hstack([self.word.transform(p), self.char.transform(p), forms]).tocsr()


class Router:
    """One feature space + act head + topic head."""

    def __init__(self, params: dict | None = None):
        self.p = {**PARAMS, **(params or {})}

    def fit(self, rows: list[dict]) -> "Router":
        texts = [r["phrase"] for r in rows]
        self.feats = Features(self.p["form_w"]).fit(texts)
        X = self.feats.transform(texts)
        self.topic_clf = LogisticRegression(C=self.p["C_topic"], max_iter=5000, class_weight="balanced")
        self.topic_clf.fit(X, [r["topic"] for r in rows])
        idx = [i for i, r in enumerate(rows) if r["act"] != "-"]
        self.act_clf = LogisticRegression(C=self.p["C_act"], max_iter=5000, class_weight="balanced")
        self.act_clf.fit(X[idx], [rows[i]["act"] for i in idx])
        return self

    def probas(self, texts: list[str]):
        X = self.feats.transform(texts)

        def soft(clf, T):
            d = clf.decision_function(X) / T
            d = d - d.max(axis=1, keepdims=True)
            e = np.exp(d)
            return e / e.sum(axis=1, keepdims=True)

        return soft(self.act_clf, self.p["T_act"]), soft(self.topic_clf, self.p["T_topic"])
