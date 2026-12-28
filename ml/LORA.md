# Project-specific Qwen fine-tuning

Use only the bundled synthetic fixtures. The [Rust exporter](../backend/src/sft.rs) reads the local simulator for STD and LAB and the Northstar files for NS. It does not read the workspace database. Accepted feedback, external Jira and automatic training jobs are outside this experiment.

## Prepare a clean run

From the repository root with Rust and Python on PATH, export data once. These commands create local files. Keep previous runs in separate working directories, including their manifests. Never edit a mounted adapter in place.

```bash
mkdir -p .local/sft
cargo run --locked -- export-sft examples/contracts STD .local/sft/STD.json
cargo run --locked -- export-sft examples/contracts LAB .local/sft/LAB.json
cargo run --locked -- export-sft examples/northstar .local/sft/NS.json
```

The reference trainer used Ubuntu, Python 3.12 and an NVIDIA RTX 4070 Ti. It needs CUDA with BF16. Prepare the Python dependencies, [Qwen checkpoint](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507/tree/cdbee75f17c01a7cc42f958dc650907174af0554) and [converter source](https://github.com/ggml-org/llama.cpp/tree/3aac6b710) before going offline. The following example uses uv. Run it in Bash at the repository root.

```bash
export QWEN_BASE="$HOME/ariadne-ml/base" LLAMA_CPP="$HOME/ariadne-ml/llama"
uv venv --python 3.12 "$HOME/ariadne-ml/.venv"
source "$HOME/ariadne-ml/.venv/bin/activate"
uv pip sync ml/lora-requirements.txt
hf download Qwen/Qwen3-4B-Instruct-2507 --revision cdbee75f17c01a7cc42f958dc650907174af0554 --local-dir "$QWEN_BASE"
mkdir -p "$LLAMA_CPP"
curl -fL https://codeload.github.com/ggml-org/llama.cpp/tar.gz/3aac6b710 | tar -xz --strip-components=1 -C "$LLAMA_CPP"
```

With those variables and the environment active, train locally and package all three adapters. The [launcher](run_lora.sh) verifies the [checkpoint hashes](qwen-base.sha256). Training and packaging refuse to overwrite existing outputs.

```bash
bash ml/run_lora.sh STD LAB NS
python3 -B ml/pack_lora.py
python3 -B -m unittest discover -s ml -p 'test*lora.py'
```

[Training](train_lora.py) uses [QLoRA](https://huggingface.co/docs/peft/developer_guides/quantization) with a frozen NF4 checkpoint, rank 8 and alpha 16 on the query and value projections of the last eight blocks. AdamW updates 655,360 parameters per project for two epochs with learning rate 0.0001, accumulation 4 and seed 731. A training example omits its own history entry. Only the answer and EOS contribute to loss. Validation uses the full training catalog and never updates weights. Training loss and validation loss use the training quantization. Measure routing separately with the deployed GGUF.

## Compare and activate

Prepare the [pinned Q4_K_M base](qwen.md) and follow the [Compose setup](../README.md). From Bash run the following command. Include `--build` on first installation.

```bash
bash deploy/compose.sh --demo --cuda --lora
```

In **Workspace → Models**, enable **Include Qwen in comparison** and **Include Qwen LoRA in comparison**. **Train models** evaluates the mounted adapter alongside the local base and trains the CPU candidates. Only the offline script updates Qwen adapters. Choose **Activate** on **Qwen3 4B · LoRA** to use it for this project. **Roll back** restores the previous model while its dependencies are available. Switch active LoRA projects to CPU or base Qwen before removing or replacing adapters.

The [Compose layer](../deploy/lora.yaml) mounts immutable-by-convention files with their SHA-256 in the path. Global scales stay at zero. The [resolver](../backend/src/lora.rs) matches the project and checks IDs and scales. A changed catalog blocks a new LoRA comparison. A missing or replaced active adapter blocks inference. The installer checks hashes against the local manifest, which must be trusted. No model server port is published.

## Reproduce the paired evaluation

Use a separate local llama.cpp server from the [pinned CUDA image](../deploy/qwen-cuda.yaml), with the same model, flags and mounts as the Compose service. For a test-only loopback endpoint, run the following in Bash with Docker Engine. Stop the test container after measuring. Never expose this unauthenticated endpoint on the network.

```bash
image=$(awk '$1 == "image:" {print $2; exit}' deploy/qwen-cuda.yaml)
docker run --rm -d --name ariadne-eval --gpus all -p 127.0.0.1:18890:8080 -v "${PWD}/.local/qwen.gguf:/models/qwen.gguf:ro" -v "${PWD}/.local/lora:/adapters:ro" "$image" --model /models/qwen.gguf --alias qwen3-4b --host 0.0.0.0 --port 8080 --offline --no-ui --no-slots --parallel 1 --ctx-size 4096 --n-gpu-layers 99 --lora-scaled /adapters/NS.gguf:0,/adapters/STD.gguf:0,/adapters/LAB.gguf:0
curl --retry-all-errors --retry 30 --retry-delay 3 -fsS http://127.0.0.1:18890/health
python3 -B ml/evaluate_lora.py --data .local/sft/NS.json --url http://127.0.0.1:18890 --output .local/lora/NS-eval.json --splits validation test blind challenge
for key in STD LAB; do
    python3 -B ml/evaluate_lora.py --data ".local/sft/$key.json" --url http://127.0.0.1:18890 --output ".local/lora/$key-eval.json" --splits validation
done
docker stop ariadne-eval
```

The [evaluator](evaluate_lora.py) keeps prompts, grammar and examples fixed and changes only the adapter scale from zero to one. The [reference report](lora-results.json) combines the training and evaluation JSON with each GGUF digest. Latencies include local runtime conditions and concurrent UI checks. The synthetic holdouts have appeared in earlier experiments.

| Set | Base correct | LoRA correct |
| --- | ---: | ---: |
| NS validation | 42/52 | 43/52 |
| NS test | 44/52 | 45/52 |
| NS blind | 75/80 | 75/80 |
| NS challenge including REVIEW | 11/18 | 10/18 |
| STD validation | 4/4 | 4/4 |
| LAB validation | 5/5 | 5/5 |

On challenge, both routed 6 of 9 routable inputs correctly. Correct abstentions fell from 5 to 4 of 9. Keep human review enabled. A single additional correct test prediction provides insufficient evidence for promotion. Next, train on more ambiguous and out-of-scope examples and reserve a fresh evaluation set.
