# RuBERT-tiny on Northstar

This is the public [cointegrated/rubert-tiny](https://huggingface.co/cointegrated/rubert-tiny) encoder, without task-specific adapters or fine-tuning. All inputs are [fictional Northstar tickets](../examples/northstar/README.md).

## Reproduce

Use Python 3.12 with CPU PyTorch 2.8.0, Transformers 4.56.2 and safetensors 0.8.0 in a separate environment. Place [model.safetensors](https://huggingface.co/cointegrated/rubert-tiny/blob/5441c5ea8026d4f6d7505ec004845409f1259fb1/model.safetensors), config.json, tokenizer.json, tokenizer_config.json, special_tokens_map.json and vocab.txt from the [same revision](https://huggingface.co/cointegrated/rubert-tiny/tree/5441c5ea8026d4f6d7505ec004845409f1259fb1) in the ignored directory `.local/rubert`. Run from the repository root.

```bash
.local/rubert-venv/bin/python -B ml/rubert_reference.py
```

The [script](rubert_reference.py) verifies the weights, loads only local files and uses built-in BERT classes. Following the model card, use the final CLS vector and L2 normalization. Join the summary and description with a newline. Predict the route of the nearest training ticket by cosine similarity, before abstention. Use ID for stable ordering and treat tied routes as uncertain. The 52 training tickets form the only search index. Each query has one known relevant training ticket.

## Results

| Model | Split | Correct route | Macro F1 | Reference in top three |
|---|---|---:|---:|---:|
| RuBERT-tiny | Validation | 18/52 | 0.2353 | 26/52 |
| E5 small | Validation | 15/52 | 0.2092 | 19/52 |
| RuBERT-tiny | Test | 17/52 | 0.2227 | 20/52 |
| E5 small | Test | 21/52 | 0.2618 | 26/52 |

Sources are the [RuBERT run](rubert-results.json) and the [Rust report](northstar-results.json), entries named `E5 small` under `models` and `test`. E5 uses [its own preprocessing](README.md). Multiply recall at three by 52 to recover the hit count. Macro F1 averages the per-class values of twice the correct count divided by the sum of actual and predicted counts. The ordering changes between splits. These small synthetic sets reuse scenarios and cannot establish superiority on production data.
