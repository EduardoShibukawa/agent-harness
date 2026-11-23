# Item 8b — relative ambiguity margin (delta): nested grouped CV on train.csv

Produced by `uv run --isolated --group train python -m src.copilot.routing.train.cv_delta` on 2026-11-19 (model params as in
model.json; hold-outs never read). Grid: 0, 0.05, 0.1, 0.15, 0.2, 0.3, 0.4. Decision: **delta = 0** — the inner CV picks
different deltas per fold and the chosen delta does not reduce errors on the outer folds (EN 93.1% vs 93.3% correct,
clarify 3.7% vs 3.5%, same off-topic and dangerous). The mechanism stays (params.delta), switched off.

```
fold 0: inner utility by delta {0.0: 0.8783, 0.05: 0.8785, 0.1: 0.8785, 0.15: 0.8785, 0.2: 0.8785, 0.3: 0.8772, 0.4: 0.8749} -> 0.05
fold 1: inner utility by delta {0.0: 0.8722, 0.05: 0.8713, 0.1: 0.8713, 0.15: 0.8713, 0.2: 0.8713, 0.3: 0.8697, 0.4: 0.8679} -> 0.0
fold 2: inner utility by delta {0.0: 0.8642, 0.05: 0.8632, 0.1: 0.8632, 0.15: 0.8632, 0.2: 0.8632, 0.3: 0.8641, 0.4: 0.8622} -> 0.0
fold 3: inner utility by delta {0.0: 0.8875, 0.05: 0.8871, 0.1: 0.8865, 0.15: 0.8865, 0.2: 0.8865, 0.3: 0.8862, 0.4: 0.8854} -> 0.0
fold 4: inner utility by delta {0.0: 0.8597, 0.05: 0.8587, 0.1: 0.8584, 0.15: 0.8581, 0.2: 0.8581, 0.3: 0.8606, 0.4: 0.8572} -> 0.3

delta chosen per outer fold: [0.05, 0.0, 0.0, 0.0, 0.3]
delta=chosen  en: n=1839 correct=93.1% clarify=3.7% off_topic=2.7% req->preview=0.1% dangerous=1 utility=0.9122
delta=chosen  pt: n=1163 correct=91.7% clarify=3.4% off_topic=4.0% req->preview=0.1% dangerous=0 utility=0.8861
delta=0.0     en: n=1839 correct=93.3% clarify=3.5% off_topic=2.7% req->preview=0.1% dangerous=1 utility=0.9127
delta=0.0     pt: n=1163 correct=91.9% clarify=3.3% off_topic=4.0% req->preview=0.1% dangerous=0 utility=0.8874
```
