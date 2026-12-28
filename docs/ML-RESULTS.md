# Model experiments

On the synthetic [routing benchmark](QUALITY.md), Qwen3 4B with a catalog and 52 training titles correctly routed 44/52 test issues (84.6%). The result exceeds 80% on this split. It gives no estimate for a new project. Keep manual confirmation enabled while measuring coverage, mistakes and review cases on independent data.

<a id="редкие-маршруты"></a>

## Rare routes

Of the 40 Northstar routes, 34 had one training issue each and six had three. The [support study](../ml/support-results.json) varied the prompt without updating Qwen weights.

| Prompt | Test | Separate set | Test, rare | Separate, rare | Incorrect routes on review cases |
|---|---:|---:|---:|---:|---:|
| All 52 titles | 44/52 | 75/80 | 30/34 | 63/68 | 4/9 |
| One title per route | 43/52 | 74/80 | 30/34 | 63/68 | 3/9 |

Centering the E5 catalog vectors improved first choice from 30/52 to 32/52. After abstention both variants made 21 correct recommendations out of 25.

Use the [benchmark prerequisites](QUALITY.md#reproduce) with the CUDA override for the recorded setup. Run from the repository root.

~~~bash
export ARIADNE_PYTHON="$PWD/.local/venv/bin/python"
cargo run --quiet --locked --bin ariadne -- evaluate examples/northstar examples/blind > .local/e5b.json
docker run --rm --network ariadne_workspace-inference --read-only -e ARIADNE_QWEN_COMPOSE=1 -e ARIADNE_QWEN=1 --mount "type=bind,source=$PWD/examples/blind,target=/app/examples/blind,readonly" ariadne:local qwen-study >.local/qrepeat10b.json
python3 -B ml/support_study.py .local/e5b.json .local/qrepeat10b.json > .local/support-results.json
~~~

<a id="масштабирование-qwen"></a>

## Scaling Qwen

The [prompt study](../ml/qwen-scale-results.json) compared a fixed title per route with up to five retrieved examples. Correct first choices rose from 363 to 377 out of 419 on the CLINC-derived INT set, fell from 44 to 41 out of 48 on synthetic WEB and stayed at 43/52 on Northstar. See the [reproduction guide](../ml/qwen-scale.md).

In the [LoRA experiment](../ml/lora-results.json) with all Northstar titles, the adapted model scored 45/52 versus 44/52 for the base model. It also suggested routes for 5/9 review cases versus 4/9. Recheck both measures before adopting an adapter.

<a id="проверка-исторических-меток"></a>

## Reviewing historical labels

The [label scan](../ml/label-scan-results.json) used training and validation rows only. A flag asks a reviewer to compare the issue with its neighbors. It does not establish that the label is wrong.

| Project | Rows | Lexical flags | Lexical + E5 flags |
|---|---:|---:|---:|
| INT | 1,679 | 54 | 345 |
| WEB | 96 | 0 | 2 |
| Northstar | 104 | 0 | 0 |

Prepare the [study datasets](../ml/external-study.md) and the [E5 environment](../ml/README.md).

~~~bash
export ARIADNE_PYTHON="$PWD/.local/venv/bin/python"
for path in .local/clinc-study .local/browser-study examples/northstar; do
    cargo run --quiet --locked --bin ariadne -- audit-labels "$path" lexical
    cargo run --quiet --locked --bin ariadne -- audit-labels "$path" e5
done
~~~

<a id="масштабирование-проверки-меток"></a>

## Scaling label review

The [scale study](../ml/review-scale-results.json) compared approximate search with 291 E5-only flags from INT. Each row describes one 50,000-row run. Each run added 48,321 synthetic printer issues to 1,679 INT rows. Repeating device numbers allowed the encoder to reuse results. The counts measure agreement with the original scan, not label accuracy.

| Distinct texts | Seconds | Flags retained | Same neighbor |
|---:|---:|---:|---:|
| 1,999 | 13.15 | 286/291 | 281/291 |
| 50,000 | 121.08 | 285/291 | 277/291 |

Run after preparing the datasets above. Measure on your own hardware before scheduling a scan.

~~~bash
python3 -B ml/review_scale.py
python3 -B ml/review_scale.py --unique
python3 -B ml/review_pairs.py
cargo test --release --lib semantic_index_50k -- --ignored --nocapture
~~~
