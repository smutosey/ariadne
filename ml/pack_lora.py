"""Verify the synthetic project adapters before publishing a local Compose manifest."""
import hashlib
import json
from pathlib import Path


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def manifest(root):
    lines = []
    for project in ('NS', 'STD', 'LAB'):
        adapter = root / 'lora' / project
        weights = adapter / 'adapter_model.safetensors'
        gguf = adapter.with_suffix('.gguf')
        report = json.loads((adapter / 'training.json').read_text())
        data = root / 'sft' / (project + '.json')
        if (report['project'] != project or report['adapter_sha256'] != digest(weights)
                or report['dataset_sha256'] != digest(data)):
            raise ValueError('Adapter, project or dataset mismatch')
        with gguf.open('rb') as f:
            if f.read(4) != b'GGUF':
                raise ValueError('Expected a converted GGUF')
        lines.extend([f'LORA_{project}={digest(gguf)}', f'PROMPT_{project}={report["prompt_sha256"]}'])
    return '\n'.join(lines) + '\n'


if __name__ == '__main__':
    root = Path('.local')
    content = manifest(root)
    with (root / 'lora' / 'adapters.env').open('x') as out:
        out.write(content)
