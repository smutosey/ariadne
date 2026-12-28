"""Offline QLoRA training for one synthetic Ariadne export. No Jira connectivity."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random
import time

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
os.environ["TOKENIZERS_PARALLELISM"] = "false"
BASE = "Qwen/Qwen3-4B-Instruct-2507"
REVISION = "cdbee75f17c01a7cc42f958dc650907174af0554"


def checksum(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def samples(data, split):
    """The training prompt must exclude the example being predicted."""
    if split not in ("train", "validation"):
        raise ValueError("Only training and validation rows can enter this process")
    if data["project"] not in ("NS", "LAB", "STD"):
        raise ValueError("Only bundled synthetic projects are supported")
    labels = set(data["allowed"]) | {"REVIEW"}
    selected = []
    seen = set()
    for row in data["rows"]:
        if row["split"] != split:
            continue
        if row["id"] in seen or row["answer"] not in labels:
            raise ValueError("Invalid training example")
        seen.add(row["id"])
        prompt = row["system"] if split == "train" else data["system"]
        if not prompt or (split == "train" and prompt == data["system"]):
            raise ValueError("Missing leave-one-out training prompt")
        selected.append((prompt, row["user"], row["answer"]))
    if not selected:
        raise ValueError("Empty partition")
    return selected


def tokenize(tok, example):
    system, user, answer = example
    messages = [{"role": "system", "content": system}, {"role": "user", "content": user}]
    prefix = tok.apply_chat_template(messages, tokenize=True, add_generation_prompt=True)
    full = tok.apply_chat_template(messages + [{"role": "assistant", "content": answer}],
                                   tokenize=True, add_generation_prompt=False)
    if full[:len(prefix)] != prefix:
        raise ValueError("Chat template changes the prefix")
    target = full[len(prefix):]
    end = target.index(tok.eos_token_id)
    if end == 0 or tok.decode(target[:end]) != answer or end + 1 > 12:
        raise ValueError("Invalid answer tokens")
    if len(full) > 4096:
        raise ValueError("Example exceeds the server context window")
    # Predict the answer and EOS only. The final prompt token predicts target[0].
    return prefix + target[:end], target[:end + 1]


def fit(args):
    import torch
    from peft import LoraConfig, get_peft_model
    from safetensors.torch import load_file
    from transformers import AutoModelForCausalLM, AutoTokenizer, BitsAndBytesConfig

    if not torch.cuda.is_available() or not torch.cuda.is_bf16_supported():
        raise RuntimeError("Training requires CUDA with BF16")
    if args.output.exists():
        raise FileExistsError("Choose a new adapter directory")
    torch.manual_seed(args.seed)
    rng = random.Random(args.seed)
    data = json.loads(args.data.read_text(encoding="utf-8"))
    tok = AutoTokenizer.from_pretrained(args.base, local_files_only=True)
    train = [tokenize(tok, ex) for ex in samples(data, "train")]
    val = [tokenize(tok, ex) for ex in samples(data, "validation")]
    print(f"project={data['project']} train={len(train)} validation={len(val)} "
          f"max_input={max(len(x) for x, _ in train+val)}", flush=True)
    quant = BitsAndBytesConfig(load_in_4bit=True, bnb_4bit_quant_type="nf4",
                               bnb_4bit_compute_dtype=torch.bfloat16,
                               bnb_4bit_use_double_quant=True)
    model = AutoModelForCausalLM.from_pretrained(
        args.base, local_files_only=True, use_safetensors=True, device_map={"": 0},
        dtype=torch.bfloat16, quantization_config=quant, attn_implementation="sdpa")
    model.config.use_cache = False
    if model.config.model_type != "qwen3" or model.config.num_hidden_layers != 36:
        raise ValueError("Unexpected base model")
    # Keep embeddings and the prefix of the network frozen. No input gradients.
    model.requires_grad_(False)
    config = LoraConfig(r=args.rank, lora_alpha=2 * args.rank, lora_dropout=0.0,
                        layers_to_transform=list(range(36 - args.layers, 36)),
                        target_modules=["q_proj", "v_proj"], bias="none", task_type="CAUSAL_LM")
    model = get_peft_model(model, config)
    params = [p for p in model.parameters() if p.requires_grad]
    if not params or any("lora_" not in k for k, p in model.named_parameters() if p.requires_grad):
        raise RuntimeError("Unexpected trainable parameters")
    count = sum(p.numel() for p in params)
    optimizer = torch.optim.AdamW(params, lr=args.lr, weight_decay=0.01)

    def loss(item):
        inputs, labels = item
        x = torch.tensor([inputs], device="cuda")
        y = torch.tensor(labels, device="cuda")
        # Avoid allocating full-vocabulary logits for the long system message.
        logits = model(input_ids=x, logits_to_keep=len(labels), use_cache=False).logits[0]
        return torch.nn.functional.cross_entropy(logits.float(), y)

    @torch.no_grad()
    def validation():
        model.eval()
        return sum(loss(item).item() for item in val) / len(val)

    start = time.monotonic()
    initial = validation()
    print(f"trainable={count} initial_val_nll={initial:.5f}", flush=True)
    history = []
    for epoch in range(args.epochs):
        model.train()
        rng.shuffle(train)
        running = 0.0
        for offset in range(0, len(train), args.accumulate):
            group = train[offset:offset + args.accumulate]
            optimizer.zero_grad(set_to_none=True)
            for item in group:
                value = loss(item)
                running += value.detach().item()
                (value / len(group)).backward()
            torch.nn.utils.clip_grad_norm_(params, max_norm=1.0, error_if_nonfinite=True)
            optimizer.step()
            print(f"epoch={epoch+1} completed={offset+len(group)}/{len(train)}", flush=True)
        report = {"epoch": epoch + 1, "train_nll": running / len(train),
                  "validation_nll": validation()}
        if not all(math.isfinite(x) for x in report.values()):
            raise RuntimeError("Non-finite training metrics")
        history.append(report)
        print(json.dumps(report), flush=True)

    args.output.mkdir(parents=True, exist_ok=False)
    model.peft_config["default"].base_model_name_or_path = BASE
    model.save_pretrained(args.output, safe_serialization=True, save_embedding_layers=False)
    weights = args.output / "adapter_model.safetensors"
    saved = load_file(weights)
    if not any("lora_B" in key and tensor.count_nonzero().item() for key, tensor in saved.items()):
        raise RuntimeError("Adapter is unchanged")
    report = {"project": data["project"], "base": BASE, "revision": REVISION,
              "prompt_sha256": hashlib.sha256(data["system"].encode()).hexdigest(),
              "dataset_sha256": checksum(args.data), "adapter_sha256": checksum(weights),
              "train": len(train), "validation": len(val), "rank": args.rank,
              "layers": args.layers, "seed": args.seed, "learning_rate": args.lr,
              "accumulate": args.accumulate, "trainable": count, "initial_val_nll": initial,
              "history": history, "device": torch.cuda.get_device_name(),
              "peak_allocated_bytes": torch.cuda.max_memory_allocated(),
              "elapsed_s": round(time.monotonic() - start, 2)}
    (args.output / "training.json").write_text(json.dumps(report, indent=2) + "\n")
    print("Adapter verified", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["data", "base", "output"]:
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--epochs", type=int, default=2)
    parser.add_argument("--lr", type=float, default=0.0001)
    parser.add_argument("--rank", type=int, default=8)
    parser.add_argument("--layers", type=int, default=8)
    parser.add_argument("--accumulate", type=int, default=4)
    parser.add_argument("--seed", type=int, default=731)
    args = parser.parse_args()
    if not (0 < args.lr <= 0.01 and 1 <= args.layers <= 36 and args.rank > 0
            and args.epochs > 0 and args.accumulate > 0):
        parser.error("Invalid training settings")
    fit(args)
