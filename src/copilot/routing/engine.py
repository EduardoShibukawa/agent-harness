"""Topic engines behind one interface (`TopicScorer.score(text) -> Scores`), both pure Python.

- `LRScorer` (default, `TOPIC_ENGINE=lr`): the exported logistic-regression router in `model.json` — TF-IDF word
  1–3 + char_wb 2–5 n-grams + the form features of `forms.py`, an act head and a topic head, softmax with
  temperature. Inference is a sparse dot product over a versioned weight table (~0.2 ms a phrase): no numpy, scipy or
  scikit-learn at runtime and no inference call, the same class of computation as the BM25 retriever (ADR-007).
  Replicates scikit-learn's `TfidfVectorizer` exactly as `train/router.py` configures it: lowercase; word analyzer =
  token_pattern.findall + word n-grams; char_wb = whitespace runs collapsed, each word padded with one space, n-grams
  inside the padded word (a word shorter than n counted once); raw counts → sublinear tf (1 + ln tf) × idf → l2 per
  vectorizer. `tests/unit/test_routing.py` proves pure == scikit-learn on every training and contract phrase.
- `LexiconScorer` (`TOPIC_ENGINE=lexicon`): the hand-written weighted lexicon of `topic_lexicon.py`, no learning — the
  documented fallback if an evaluator reads any trained classifier as a "model call" (ADR-007: 77.5% vs 91.0% on
  the independent EN hold-out, also with no question becoming a draft). It has no act head, so the act is the form
  rules alone.
"""

from __future__ import annotations

import json
import math
import re
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path
from typing import Protocol

from src.copilot.routing.forms import FORM_NAMES, form_vector, prep
from src.copilot.routing.topic_lexicon import topic_scores

HERE = Path(__file__).resolve().parent
MODEL_PATH = HERE / "model.json"
MODEL_FORMAT, MODEL_VERSION = "alti-routing/model", 1
TOPICS = (
    "autopay",
    "call",
    "chat",
    "email",
    "judgment",
    "link",
    "none",
    "plan",
    "policy_misc",
    "read:balance",
    "read:history",
    "read:oldest",
    "read:settlements",
    "reminder",
    "schedule",
    "scheduled_msg",
    "sms",
)
ACTS = ("ask", "question", "request")
_WHITE_SPACES = re.compile(r"\s\s+")  # sklearn _VectorizerMixin._white_spaces


@dataclass(frozen=True)
class Scores:
    """One phrase's distributions: topic classes/probabilities, and the act head's (None for the lexicon)."""

    topic_classes: tuple[str, ...]
    topic_probs: tuple[float, ...]
    act_classes: tuple[str, ...] | None = None
    act_probs: tuple[float, ...] | None = None


class TopicScorer(Protocol):
    name: str
    params: dict

    def score(self, text: str) -> Scores: ...


class _Vectorizer:
    def __init__(self, d: dict):
        self.analyzer = d["analyzer"]
        self.min_n, self.max_n = d["ngram_range"]
        self.lowercase = d["lowercase"]
        if not (d["sublinear_tf"] and d["norm"] == "l2"):
            raise ValueError("model.json: only sublinear tf with l2 norm is supported")
        self.token_re = re.compile(d["token_pattern"]) if self.analyzer == "word" else None
        self.index = {t: i for i, t in enumerate(d["vocab"])}
        self.idf = d["idf"]
        self.size = len(d["vocab"])

    def _word_ngrams(self, doc: str) -> list[str]:
        assert self.token_re is not None
        tokens = self.token_re.findall(doc)
        out = list(tokens) if self.min_n == 1 else []
        for n in range(max(self.min_n, 2), min(self.max_n + 1, len(tokens) + 1)):
            for i in range(len(tokens) - n + 1):
                out.append(" ".join(tokens[i : i + n]))
        return out

    def _char_wb_ngrams(self, doc: str) -> list[str]:
        doc = _WHITE_SPACES.sub(" ", doc)
        out = []
        for w in doc.split():
            w = " " + w + " "
            w_len = len(w)
            for n in range(self.min_n, self.max_n + 1):
                offset = 0
                out.append(w[offset : offset + n])
                while offset + n < w_len:
                    offset += 1
                    out.append(w[offset : offset + n])
                if offset == 0:
                    break
        return out

    def transform(self, doc: str) -> dict[int, float]:
        if self.lowercase:
            doc = doc.lower()
        grams = self._word_ngrams(doc) if self.analyzer == "word" else self._char_wb_ngrams(doc)
        counts: dict[int, int] = {}
        for g in grams:
            j = self.index.get(g)
            if j is not None:
                counts[j] = counts.get(j, 0) + 1
        vec = {j: (math.log(c) + 1.0) * self.idf[j] for j, c in sorted(counts.items())}
        norm = math.sqrt(sum(v * v for v in vec.values()))
        return {j: v / norm for j, v in vec.items()} if norm > 0.0 else vec


class _Linear:
    def __init__(self, d: dict):
        self.classes = tuple(d["classes"])
        self.coef = d["coef"]  # [k][f]
        self.intercept = d["intercept"]

    def logits(self, x: list[tuple[int, float]]) -> list[float]:
        out = []
        for k, row in enumerate(self.coef):
            s = 0.0
            for f, v in x:
                s += v * row[f]
            out.append(s + self.intercept[k])
        return out


def softmax_t(logits: list[float], T: float) -> list[float]:
    z = [v / T for v in logits]
    m = max(z)
    e = [math.exp(v - m) for v in z]
    s = sum(e)
    return [v / s for v in e]


class LRScorer:
    """The exported router (model.json), inferred in pure Python."""

    name = "lr"

    def __init__(self, model: dict):
        if model.get("format") != MODEL_FORMAT or model.get("version") != MODEL_VERSION:
            raise ValueError(f"model.json: unknown format {model.get('format')!r} v{model.get('version')!r}")
        if model["form_names"] != FORM_NAMES:
            raise ValueError(
                "model.json: forms.py form features differ from the exported model (re-run make train-router)"
            )
        self.meta = {k: model[k] for k in ("train_sha256", "params_sha256", "sklearn_version", "version")}
        self.params = dict(model["params"])
        head = model["head"]
        self.word, self.char = _Vectorizer(head["word"]), _Vectorizer(head["char"])
        self.form_w = head["form_w"]
        self.act, self.topic = _Linear(head["act"]), _Linear(head["topic"])

    def features(self, text: str) -> list[tuple[int, float]]:
        p = prep(text)
        x = sorted(self.word.transform(p).items())
        off = self.word.size
        x += [(off + j, v) for j, v in sorted(self.char.transform(p).items())]
        off += self.char.size
        x += [(off + j, v) for j, v in enumerate(form_vector(text, self.form_w)) if v != 0.0]
        return x

    def score(self, text: str) -> Scores:
        x = self.features(text)
        return Scores(
            topic_classes=self.topic.classes,
            topic_probs=tuple(softmax_t(self.topic.logits(x), self.params["T_topic"])),
            act_classes=self.act.classes,
            act_probs=tuple(softmax_t(self.act.logits(x), self.params["T_act"])),
        )


class LexiconScorer:
    """Hand-written weighted lexicon (no learning); thresholds from the PoC's nested CV."""

    name = "lexicon"

    def __init__(self, params: dict | None = None):
        self.params = {"conf_min": 0.6, "req_min": 0.7, "delta": 0.0, **(params or {})}
        self.meta = {"engine": "lexicon"}

    def score(self, text: str) -> Scores:
        return Scores(topic_classes=TOPICS, topic_probs=tuple(topic_scores(text, list(TOPICS))))


@lru_cache(maxsize=4)
def load_scorer(engine: str = "lr", path: str = str(MODEL_PATH)) -> TopicScorer:
    """The configured topic engine, loaded once per process (model.json: ~0.1 s, then ~0.2 ms a phrase)."""
    if engine == "lexicon":
        return LexiconScorer()
    if engine != "lr":
        raise ValueError(f"TOPIC_ENGINE must be 'lr' or 'lexicon', not {engine!r}")
    with open(path, encoding="utf-8") as f:
        return LRScorer(json.load(f))
