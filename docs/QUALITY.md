# Routing and retrieval quality

The [recorded comparison](../ml/quality-results.json) uses 52 synthetic training issues across 40 [Northstar routes](../examples/northstar/README.md). The test has 52 issues with known destinations. The [separate set](../examples/blind/README.md) has two new scenarios per route, one in each language. Both sets have now been examined.

| Model | First choice, test | Correct among recommendations | Coverage, test | First choice, separate set |
|---|---:|---:|---:|---:|
| Word TF-IDF | 11/52 | 8/26 | 26/52 | 24/80 |
| Character TF-IDF | 15/52 | 8/31 | 31/52 | 32/80 |
| E5 small | 21/52 | 12/25 | 25/52 | 33/80 |
| E5 + Linfa | 14/52 | 13/26 | 26/52 | 10/80 |
| E5 + catalog | 30/52 | 21/25 | 25/52 | 51/80 |
| Qwen3 4B with examples | 44/52 | 44/50 | 50/52 | 75/80 |

For the Rust pipeline, first choice counts the highest positive score before abstention. For Qwen an abstention counts as a miss. Coverage counts issues that received a recommendation. For example, E5 with the catalog got 21 of its 25 suggestions right and left 27 issues for review.

**Check false routes separately.** Qwen got 6 of 9 routable challenge issues right and suggested routes for 4 of 9 cases that required review. These samples are too small to set per-route automation thresholds. See the [model experiments](ML-RESULTS.md).

## Similar issues

E5 with the catalog, selected on validation, returned a relevant result in the first three for 26 of 52 test queries. Hit rate and recall were both 0.50 and mean reciprocal rank was 0.436. The evaluation precedes visibility and JQL filters. The Qwen classification score says nothing about the relevance of retrieved issues.

## Reproduce

From the repository root, prepare the [E5 environment](../ml/README.md) and start [Qwen in Compose](../ml/qwen.md#docker-compose) with project name `ariadne`. Change the network prefix if you use another project name.

~~~bash
export ARIADNE_PYTHON="$PWD/.local/venv/bin/python"
cargo run --quiet --locked --bin ariadne -- evaluate examples/northstar examples/blind > .local/quality-e5.json
for split in test challenge blind validation; do
    docker run --rm --pull never --network ariadne_lab-inference --mount "type=bind,source=$PWD/examples/blind,target=/app/examples/blind,readonly" -e ARIADNE_QWEN=1 -e ARIADNE_QWEN_COMPOSE=1 -e ARIADNE_FEWSHOT=1 ariadne:local qwen "$split" > ".local/quality-qwen-$split.json"
done
python3 -B -X utf8 ml/quality_summary.py .local
~~~
