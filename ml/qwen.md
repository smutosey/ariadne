# Local catalog classification

This experiment uses [Qwen3-4B-Instruct-2507](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507) via the [llama.cpp HTTP server](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md). [Rust](../backend/src/catalog_llm.rs) constructs a fixed prompt from the stored catalog and constrains output to a known route code or REVIEW. Few-shot mode includes the historical training summaries and IDs of their routes. Each new input contains only the summary and description. No weights are updated. Run only on a trusted local machine with synthetic data.

## Linux setup

Prepare the dependencies before going offline. The reference run used an RTX 4070 Ti and the Vulkan build of [llama.cpp b13735](https://github.com/ggml-org/llama.cpp/releases/tag/b13735). Install the corresponding Linux build in .local/llama. Use the [pinned Unsloth Q4_K_M file](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/blob/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf) as .local/qwen.gguf. Both assets are external to the source distribution.

| File | SHA-256 verified before running |
|---|---|
| Qwen3-4B-Instruct-2507-Q4_K_M.gguf | 3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597 |

Run in a dedicated terminal at the repository root. Stop with Ctrl+C. Keep the port local. Ariadne assumes this operator-supplied server uses the specified model.

~~~bash
.local/llama/llama-server --model .local/qwen.gguf --offline --no-webui --no-slots --parallel 1 --ctx-size 4096 --host 127.0.0.1 --port 18791
~~~

In another terminal, with the [release binary and UI built](../README.md), compare catalog-only mode and few-shot mode. Run validation before test. Keep test, challenge and blind out of model selection.

~~~bash
export ARIADNE_FEWSHOT='0'
target/release/ariadne qwen validation
export ARIADNE_FEWSHOT='1'
target/release/ariadne qwen validation
target/release/ariadne qwen test
target/release/ariadne qwen challenge
target/release/ariadne qwen blind
ARIADNE_QWEN=1 ARIADNE_PYTHON="$PWD/.local/venv/bin/python" target/release/ariadne serve examples/northstar
~~~

Omit `ARIADNE_PYTHON` if the [E5 encoder](README.md) is unavailable. The lab uses character TF-IDF for retrieval in that case. The generator does not provide calibrated confidence. Similarity in the UI is the retrieval score. A missing Qwen service is an error. Without `ARIADNE_QWEN=1` the basic lab needs no local HTTP model server.

In the native [workspace](../CONTRIBUTING.md#native-workspace), `ARIADNE_QWEN=1` adds a candidate at training time. Activate it explicitly. Both the training set and the classes differ from Northstar. Restart with the same model server to keep using it. The base Compose file uses built-in TF-IDF. Add the Qwen override for local inference. The fixed prompt window and alphanumeric route codes are pilot limits.

## Evidence

- [Catalog only](qwen-results.json)
- [Few-shot validation](qwen-fewshot-validation.json), [test](qwen-fewshot-test.json), [challenge](qwen-fewshot-challenge.json) and [blind](qwen-fewshot-blind.json)
- [Comparison with encoder baselines](../docs/ML-RESULTS.md)

Timing includes a local HTTP request for one issue at a time. It depends on warmup and prompt reuse. It excludes Jira, PostgreSQL, model startup and retrieval. The measured timings do not establish end-to-end performance.

## Docker Compose

Download the GGUF linked above to `.local/qwen.gguf`. The [Linux launcher](../deploy/compose.sh) checks its SHA-256. The CLI procedure assumes you have checked it yourself. Configure [Compose credentials](../deploy/README.md) first. Use the same project name and file set throughout.

    export ARIADNE_WORKSPACE_IMAGE=ariadne:local ARIADNE_FIXTURE_IMAGE=ariadne-jira-fixture:local
    docker compose -f compose.yaml -f deploy/qwen.yaml pull --policy always qwen
    docker compose -f compose.yaml -f deploy/qwen.yaml build
    docker compose -f compose.yaml -f deploy/qwen.yaml --profile demo up -d --wait --no-build --pull never

For NVIDIA add `-f deploy/qwen-cuda.yaml` after the Qwen file in each command. For isolated mode also include `-f deploy/isolated.yaml`. The [CPU override](../deploy/qwen.yaml) and [CUDA override](../deploy/qwen-cuda.yaml) pin llama.cpp images by digest. Only the server mounts the model. The two clients use separate internal networks. There is no host port for the inference API.

The workspace uses the current project catalog and training examples at validation and prediction time. Its Train models switch controls this request only. Scheduled training uses the installation default. Choose a TF-IDF model before removing the server. An active Qwen model will report an error if inference becomes unavailable. On the Models screen refresh status, train with the switch off if necessary and activate TF-IDF.

To run the mutating browser test on a disposable deployment with demo enabled, set ARIADNE_ADMIN_PASSWORD and ARIADNE_TEST_PORT to the workspace port's matching credentials and port, then run `node frontend/tests/qwen.mjs`.
