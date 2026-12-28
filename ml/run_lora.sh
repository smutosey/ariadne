#!/usr/bin/env bash
# Run from the repository root with the pinned Python environment active.
set -euo pipefail
: "${QWEN_BASE:?Set QWEN_BASE to the local unquantized Hugging Face model directory}"
: "${LLAMA_CPP:?Set LLAMA_CPP to the local llama.cpp source directory}"
export HF_HUB_OFFLINE=1 HF_HUB_DISABLE_TELEMETRY=1
umask 077
checksums="$PWD/ml/qwen-base.sha256"
(cd "$QWEN_BASE" && sha256sum --check "$checksums")
mkdir -p .local/lora
for project in "${@:-}"; do
    case "$project" in STD|LAB|NS) ;; *) echo 'Pass one or more projects (STD LAB NS)' >&2; exit 1 ;; esac
    output=".local/lora/$project"
    if [[ -e "$output" || -e "$output.gguf" ]]; then
        echo 'Choose a clean output directory. Existing adapters are never overwritten.' >&2
        exit 1
    fi
    python -B ml/train_lora.py --base "$QWEN_BASE" --data ".local/sft/$project.json" --output "$output"
    python -B "$LLAMA_CPP/convert_lora_to_gguf.py" --base "$QWEN_BASE" --outtype f16 --outfile "$output.gguf" "$output"
done
