# Local E5 reference encoder

This CPU-only process supplies vectors for the [encoder comparison](../docs/ML-RESULTS.md). The Rust application owns feature construction, training and routing. This adapter lets us check the exported model with the Python ONNX Runtime API before committing to a production runtime. It does not expose a network service.

## Preparation

Use CPython 3.12 and the packages pinned in [requirements.txt](requirements.txt). For an isolated host, prepare the complete wheel set for the target OS and Python version beforehand. From the repository root in Bash, with a pre-created virtual environment and local wheels, run

```bash
.local/venv/bin/python -m pip install --no-index --find-links .local/wheels -r ml/requirements.txt
```

Place the following files from the same model revision in the ignored directory `.local/e5`. The process checks SHA-256 before loading either artifact. Never commit the files.

| Source | Local name | SHA-256 |
|---|---|---|
| [ONNX export](https://huggingface.co/intfloat/multilingual-e5-small/blob/614241f622f53c4eeff9890bdc4f31cfecc418b3/onnx/model.onnx) | model.onnx | ca456c06b3a9505ddfd9131408916dd79290368331e7d76bb621f1cba6bc8665 |
| [Tokenizer](https://huggingface.co/intfloat/multilingual-e5-small/blob/614241f622f53c4eeff9890bdc4f31cfecc418b3/tokenizer.json) | tokenizer.json | 0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39 |

## Protocol

```bash
printf '%s\n' '["Example title\nExample description","Another title\n"]' | .local/venv/bin/python ml/encoder.py .local/e5
```

Send a UTF-8 JSON array of unprefixed strings per line. Each response is a flushed JSON line containing one 384-dimensional float32 vector per input, in order. An empty array yields an empty array. Keep the process alive for multiple requests. Malformed input or a runtime error terminates it with a nonzero exit code. The adapter reports generic errors on stderr without printing request text.

Following the [E5 model card](https://huggingface.co/intfloat/multilingual-e5-small), the encoder prefixes both historical and incoming tickets with `query: ` for symmetric similarity and classification. It truncates at 512 tokens, excludes padding from mean pooling and L2-normalizes each vector. The script runs entirely from local files.
