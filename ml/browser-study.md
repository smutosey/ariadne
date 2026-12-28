# Bilingual browser routing study

From the repository root, use Python 3.10+ and a fresh output directory.

```bash
python3 -B ml/browser_study.py .local/browser-study
cargo run --quiet --locked --bin ariadne -- evaluate .local/browser-study
```

[The generator](browser_study.py) uses the Python standard library for offline fixture preparation alongside the other ML tools. It requires no additional packages, network, GPU or application runtime changes. Rust performs feature extraction, training and evaluation. To check reproducibility generate into another fresh directory and compare the five JSON files byte for byte.

## Data lineage

[The product snapshot](browser-products.json) contains six entries from [Wikidata structured data, CC0](https://www.wikidata.org/wiki/Wikidata:Licensing). Only IDs, revision numbers and product labels are imported. The labels use English and Russian where available, with the shared multilingual label as fallback. Each product is the entire description field for every example in its group. To inspect a revision, open the relevant item with the query parameter `?oldid=REVISION` from the snapshot. Group assignments are local.

| Group | External product labels | Rows |
|---|---|---:|
| Training | [Firefox](https://www.wikidata.org/wiki/Q698), [Chrome](https://www.wikidata.org/wiki/Q777), [Edge](https://www.wikidata.org/wiki/Q18698690) | 72 |
| Validation | [Safari](https://www.wikidata.org/wiki/Q35773) | 24 |
| Test | [Brave](https://www.wikidata.org/wiki/Q22906900), [Opera GX](https://www.wikidata.org/wiki/Q65041106) | 48 |
| Challenge | Same products as test | 12 |

All summaries, labels for routing, profiles and timestamps are fictional. No external service desk records were used. These reports do not describe verified behavior of any named product. Each product has a distinct English and Russian summary for each of 12 routes, giving 6 × 2 × 12 = 144 cases. A further 6 ambiguous or out-of-scope requests require review and 6 contrastive cases have a route, giving 156 rows overall. Splits are chronological by construction. The generator rejects repeated summaries ignoring case. No relevance judgments are provided.

## Baseline

With local text baselines only, Char TF-IDF was selected on validation (17/24 vs 13/24 Word TF-IDF). Its first choice before abstention was correct on 20/48 test cases (41.67%) vs 17/48 for Word TF-IDF. The product and phrasing both change between groups, so this test cannot isolate their effects. Wording can overlap across cases and cases share an author. Evaluate this separate WEB project independently of Northstar. Results do not establish production accuracy or an improvement on existing projects.
