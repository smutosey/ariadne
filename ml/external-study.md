# External evaluation fixtures

These are separate local CLI projects. Their labels have no mapping to Northstar, so never pool the scores. Keep generated data under the ignored .local directory. No live Jira, external inference service or model download is involved.

## INT

Source [CLINC150 data_full.json](https://github.com/clinc/oos-eval/blob/master/data/data_full.json) by [Larson et al., 2019](https://aclanthology.org/D19-1131/), under the [repository license](https://github.com/clinc/oos-eval/blob/master/LICENSE), [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/). The original queries were collected for intent classification. They are English utterances, not authentic Jira tickets. The [adapter](clinc_study.py) checks a fixed SHA-256 digest, selects 14 intents in four fictional teams and creates local issue IDs and synthetic dates. Input text is retained as the summary. Descriptions are empty. No authors or ticket metadata are imported. Keep the generated attribution with any derivative.

From the project root in Bash, use a fresh destination. The first command requires network access. Skip it when using a verified local copy.

```bash
mkdir -p .local
curl -fsSL https://raw.githubusercontent.com/clinc/oos-eval/master/data/data_full.json -o .local/clinc-a4.json
python3 -B ml/clinc_study.py .local/clinc-a4.json .local/clinc-study
cargo run --release --quiet --locked --bin ariadne -- evaluate .local/clinc-study
```

Preserve the original train, validation and test partitions. Remove repeated summaries in that order after Unicode NFKC normalization, case folding and removal of non-alphanumeric characters. Two duplicates dropped from 14 × (100 + 20 + 30) = 2,100. Add the original 1,000 out-of-scope test requests as review-only challenges. Total after filtering equals 1,399 + 280 + 419 + 1,000 = 3,098. The timestamps only encode split order. This does not measure temporal drift.

[Recorded metrics](external-results.json) use CPU TF-IDF. Word won validation with 237/280 vs 234/280. On test Word scored 345/419 and Char 353/419 before rejection. On the separate challenge Word answered 97/1,000 and Char 5/1,000 when all should have gone to review. Here n counts routable cases, hence zero on this challenge. No Qwen benchmark on INT.

## WEB

Generate the [browser study](browser-study.md) first. To repeat the two local Qwen3 4B measurements with the default CUDA demo network and image, mount the generated directory read-only inside a disposable CLI container. The mount only overrides the CLI input for that process.

```bash
for split in test challenge; do
    docker run --rm --network ariadne_workspace-inference --read-only -e ARIADNE_QWEN_COMPOSE=1 -e ARIADNE_QWEN=1 -e ARIADNE_FEWSHOT=1 --mount "type=bind,source=$PWD/.local/browser-study,target=/app/examples/northstar,readonly" ariadne:local qwen $split > ".local/web-$split.json"
done
```

With 72 training titles in context, Qwen answered 46 of 48 test requests correctly and deferred two. It answered all six routable challenge cases correctly but also answered two of six review cases. Only one Qwen run is reported. The synthetic fixture is small and possible overlap with pretraining is unknown. No quality gate uses these measurements.
