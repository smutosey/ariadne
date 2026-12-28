"""Local E5 reference encoder. Protocol: one UTF-8 JSON batch per line."""

import hashlib
import json
import sys
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Padding, Tokenizer, Truncation

ort.disable_telemetry_events()

FILES = {
    "model.onnx": "ca456c06b3a9505ddfd9131408916dd79290368331e7d76bb621f1cba6bc8665",
    "tokenizer.json": "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
}
BATCH_SIZE = 8
DIMENSIONS = 384


class Encoder:
    def __init__(self, directory: Path):
        for name, expected in FILES.items():
            with (directory / name).open("rb") as source:
                if hashlib.file_digest(source, "sha256").hexdigest() != expected:
                    raise ValueError("unexpected E5 artifact")

        tokenizer = Tokenizer.from_file(str(directory / "tokenizer.json"))
        tokenizer.truncation = Truncation(max_length=512)
        # The pinned E5 tokenizer assigns token ID 1 to <pad>.
        tokenizer.padding = Padding(pad_token="<pad>", pad_id=1)
        self.tokenizer = tokenizer.compile()
        options = ort.SessionOptions()
        options.log_severity_level = 3
        self.session = ort.InferenceSession(
            str(directory / "model.onnx"),
            sess_options=options,
            providers=["CPUExecutionProvider"],
        )
        self.inputs = {node.name for node in self.session.get_inputs()}

    def _batch(self, texts: list[str]) -> np.ndarray:
        encoded = self.tokenizer.encode_batch(["query: " + text for text in texts])
        mask = np.array([item.attention_mask for item in encoded], dtype=np.int64)
        feeds = {
            "input_ids": np.array([item.ids for item in encoded], dtype=np.int64),
            "attention_mask": mask,
        }
        if "token_type_ids" in self.inputs:
            feeds["token_type_ids"] = np.array(
                [item.type_ids for item in encoded], dtype=np.int64
            )
        hidden = self.session.run(["last_hidden_state"], feeds)[0]
        if hidden.shape != (*mask.shape, DIMENSIONS):
            raise ValueError("unexpected E5 output shape")
        # Ignore padding even when the longest ticket in this batch changes.
        hidden[mask == 0] = 0
        vectors = hidden.sum(axis=1, dtype=np.float32)
        lengths = mask.sum(axis=1, keepdims=True, dtype=np.float32)
        if np.any(lengths == 0):
            raise ValueError("empty attention mask")
        vectors /= lengths
        norms = np.linalg.norm(vectors, axis=1, keepdims=True)
        if not np.all(np.isfinite(norms) & (norms > 0)):
            raise ValueError("invalid E5 output")
        return vectors / norms

    def encode(self, texts: list[str]) -> list[list[float]]:
        if not isinstance(texts, list) or not all(isinstance(s, str) for s in texts):
            raise ValueError("expected an array of strings")
        output = []
        for start in range(0, len(texts), BATCH_SIZE):
            output.extend(self._batch(texts[start : start + BATCH_SIZE]).tolist())
        return output


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: encoder.py MODEL_DIRECTORY", file=sys.stderr)
        return 2
    try:
        encoder = Encoder(Path(sys.argv[1]))
    except Exception:
        print("Cannot load E5. Check local files, checksums and runtime.", file=sys.stderr)
        return 1
    for line in sys.stdin.buffer:
        try:
            vectors = encoder.encode(json.loads(line.decode("utf-8")))
            print(json.dumps(vectors, allow_nan=False, separators=(",", ":")), flush=True)
        except Exception:
            # Exceptions from parsers or native bindings can include ticket data.
            print("Cannot encode this batch.", file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
