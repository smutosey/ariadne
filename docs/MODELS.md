# Models and training

Start with **Models → Train models** in a synthetic workspace project. The default installation needs a CPU and the project's resolved issues. It trains two classifiers locally without downloading weights.

## Where the work runs

| Compose service | Local build image | Responsibility |
| --- | --- | --- |
| `workspace` | `ariadne:local` | Serves the UI and API on port 8787. The Rust process trains, evaluates and runs project models. It saves model bundles in the volume mounted at `/app/models`. |
| `db` | `postgres:18-bookworm` | Stores project settings, model selections, feedback and job history. Back it up together with the model volume. |
| `fixture` | `ariadne-jira-fixture:local` | Runs the Python Jira simulator with synthetic issues and its own state volume. |
| `lab` | `ariadne:local` | With `--demo`, runs an independent benchmark on the bundled Northstar dataset at port 8788. Its model selector affects the lab only. |

The [Dockerfile](../Dockerfile) builds the workspace and simulator images. The [Compose launcher](../deploy/README.md) prepares and starts the services. Manual and scheduled training share one training slot in the workspace. A concurrent request receives HTTP 429 while that slot is occupied. The [intake workers](../backend/src/intake.rs) process incoming issues separately. `ARIADNE_IMPORT_WORKERS` defaults to 2 in Compose and accepts 1 through 8. Increasing this setting does not increase training parallelism.

## Choose a project model

1. Check the project's data source and profile. STD and LAB use the simulator. A project created with a Jira connection reads from that connection. The [workspace](../backend/src/workspace.rs) prevents changing a saved project's connection. Live Jira compatibility is unverified. Use synthetic data for evaluation.
2. Run **Train models**. [Dataset preparation](../backend/src/project.rs) filters resolved history by issue type and training query. Each eligible issue needs a nonempty first input and one unambiguous route mapping. At least five issues must qualify. The oldest 80%, rounded down, must represent at least two routes. The remainder is for validation.
3. Compare **Word TF-IDF** and **Char TF-IDF** on the same validation split. [Rust](../backend/src/ml.rs) learns the vocabulary and term weights from the training split. Inspect accuracy, macro F1 and per-route results before choosing **Activate**. A new run replaces the pending candidate. The first activation is manual.
4. Check an issue without a matching rule. The model can suggest a route or leave the decision for review. Refresh the related-issue index after activation. Its search filter is independent of the training query. See [activation and rollback](GUIDE.md#model-activation).

Under **Advanced settings → Cross-project experiment**, an administrator can [compare TF-IDF results](../backend/src/experiments.rs) with and without examples from one other project. Both must have identical ordered inputs. Map only equivalent routes. The comparison adds distinct mapped training rows created before the target validation period. It returns aggregate scores only. There is no pooled model to activate or shared search index.

## Optional local models

Prepare the files below before starting the [launcher](../deploy/README.md). The repository contains no pretrained weights.

**E5 for label review.** Follow the [multilingual-e5-small download and checksum instructions](../ml/README.md) for `.local/e5/model.onnx` and `.local/e5/tokenizer.json`. With `--e5`, the `ariadne:local-e5` workspace runs a local [Python ONNX Runtime process](../ml/encoder.py) on CPU. Use **Data quality** to find similar issues with conflicting labels. This option leaves the workspace classifiers unchanged.

**Qwen for classification.** Place the [pinned Qwen3-4B-Instruct-2507 Q4_K_M file](../ml/qwen.md) at `.local/qwen.gguf`. Use `--qwen` for CPU or `--cuda` for NVIDIA. A separate `qwen` service runs llama.cpp on an internal network. In **Models**, select **Include Qwen in comparison**, train and activate manually. This evaluates prompts on validation issues without changing Qwen's weights. The [classifier](../backend/src/catalog_llm.rs) returns an alphanumeric route code or `REVIEW` without calibrated confidence. For larger histories, [retrieve examples per request](GUIDE.md#qwen-retrieval) or cap examples per route. Both options use the training split and exclude LoRA. In standard Compose, Char TF-IDF retrieves related issues for Qwen. Activate a CPU model before stopping the Qwen service.

**LoRA for synthetic projects.** Follow the [offline training guide](../ml/LORA.md) to export synthetic examples, train adapters in a separate Python environment with CUDA with the original Qwen checkpoint and package them as GGUF files. For STD or LAB, admins can also use **Advanced settings → Export Qwen training data** for up to 500 eligible issues. Keep exported prompts private. The launcher expects `NS.gguf`, `STD.gguf`, `LAB.gguf` and `adapters.env` under `.local/lora/`. Start with `--lora`, then enable **Include Qwen LoRA in comparison** alongside base Qwen. The workspace verifies the project prompt and adapter before use. The [adapter selection](../backend/src/lora.rs) is project-specific. The supplied workflow covers STD and LAB in the workspace and NS in the lab.
