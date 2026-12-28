# Scaling local Qwen

Start the [local CUDA demo](LORA.md) with the NS adapter for the optional LoRA comparison. Generate [INT and WEB](external-study.md) locally at the documented paths. From the repository root, use a fresh destination.

```bash
python3 -B ml/qwen_scale.py .local/scale-run --with-lora
python3 -B ml/qwen_scale.py .local/scale-run --with-lora --summarize
```

Omit --with-lora to skip the two full-prompt NS controls. The [runner](qwen_scale.py) requires the standard demo names and the updated ariadne:local image. It runs one CLI process per split. Each INT and WEB mount is read-only. The runner checks counts against targets, prompt identity across splits and the configured 4096 token ceiling. Save the aggregate output as UTF-8. [Measured results](qwen-scale-results.json) omit texts and individual predictions.

The CLI supports `ariadne qwen-scale DATA SPLIT static 1` for one distinct early title per class and `ariadne qwen-scale DATA SPLIT retrieved 5` for up to five nearest titles across the training set. For compatible small catalogs use `all` and `lora` without a count. Only the matching project adapter with the original prompt fingerprint is accepted. No adapter was trained in this study.

[Retrieval](../backend/src/qwen_retrieval.rs) uses word TF-IDF over summary and description, cosine ranking with chronological ties, a maximum of 160 characters per title and a 2048-byte JSON array. Instructions and the current issue are outside that budget. Large catalogs or very long issues can still exceed the context window. The same saved index is used during validation and live prediction. The underlying model weights are unchanged.

Run `cargo test --lib qwen_retrieval_50k -- --ignored --nocapture` for an isolated CPU smoke test. It repeats synthetic Northstar data with unique device terms. A local debug run built the catalog in 1.62 s, serialized to 24,847,096 bytes and recorded 169.1 microseconds p95 across 100 narrow lookups. This excludes inference, artifact loading and database operations. End-to-end Qwen timings are from single sequential runs under varying host load.

## Label audit

Before interpreting the scores, run the [screen](check_labels.py) against the pinned fixtures. The report lists IDs and reasons without ticket text. A changed snapshot requires a new review. The optional quarantine creates separate data and removes flagged training rows only. Evaluation rows and original labels are never changed.

```bash
python3 -B ml/check_labels.py examples/northstar
python3 -B ml/check_labels.py .local/clinc-study --quarantine .local/clinc-study-strict
python3 -B ml/check_labels.py .local/browser-study --quarantine .local/browser-study-strict
python3 -B ml/qwen_scale.py .local/screened-run --quarantine
python3 -B -m unittest discover -s ml -p test_labels.py
```

[Audit totals](label-audit.json) include duplicate and conflict checks across each project. INT is a broad source taxonomy. Pairing and unpairing can belong to one support team, and meeting-room availability can fall under scheduling. The stricter screen flags those boundaries and requests lacking explicit English intent cues. WEB flags are individual judgments. The three ambiguous INT out-of-scope cases retain their review targets. NS has a separate manual review of thematic cues. The screen does not certify semantic correctness or adjudicate model errors. Check action, affected service, negation, multiple intents and the team's routing definition before accepting or changing a label. Keep these projects separate and preserve the original benchmark for comparison. [Screened training results](qwen-screened-results.json).
