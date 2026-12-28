# E5 route prototypes on Northstar

The equal-weight blend classified **27 of 52** validation tickets correctly.
Nearest neighbour classified **15 of 52**. The difference in counts was
8 for English, 4 for mixed language and 0 for Russian.

These are exploratory results. [Northstar](../examples/northstar/README.md)
repeats scenarios across languages. Of 40 routes, 34 have just one training
ticket, so their uncentered centroids equal their single examples. English
route names may favour English inputs. Validation alone cannot establish
production quality or justify automatic routing.

## Full coverage

Counts are correct predictions. Macro F1 averages
`2 × true positives / (actual count + predicted count)` over the union of
observed and predicted routes in each group.

| Method | All /52 | RU /17 | EN /18 | Mixed /17 | Macro F1 | Median margin |
|---|---:|---:|---:|---:|---:|---:|
| 1NN | 15 | 9 | 3 | 3 | .209 | .00798 |
| Centroid | 19 | 9 | 4 | 6 | .179 | .00591 |
| Centered 1NN | 18 | 10 | 2 | 6 | .226 | .04191 |
| Centered centroid | 22 | 11 | 3 | 8 | .313 | .04603 |
| Route text | 18 | 1 | 10 | 7 | .309 | .00908 |
| Blend | 27 | 9 | 11 | 7 | .434 | .00803 |

## Precision by coverage

Margin is the cosine score difference between the two best **distinct
routes**. For each method, take the largest margins up to the target
fraction of validation tickets, rounding the count up and including ties.
Apply the same cutoff across languages. Coverage is accepted / total.
Cells show precision as correct / accepted.

| Method | 100% | 75% | 50% | 25% |
|---|---:|---:|---:|---:|
| 1NN | 15/52 | 13/39 | 10/26 | 6/13 |
| Centroid | 19/52 | 16/39 | 12/26 | 8/13 |
| Centered 1NN | 18/52 | 16/39 | 13/26 | 6/13 |
| Centered centroid | 22/52 | 18/39 | 13/26 | 6/13 |
| Route text | 18/52 | 17/39 | 11/26 | 8/13 |
| Blend | 27/52 | 26/39 | 19/26 | 10/13 |

Even the highest-margin quarter of blend predictions contains three errors.
Cutoffs describe this sample. Margins are uncalibrated.

## Reproduction

Follow the [local encoder setup](README.md). From the repository root run
`python3 -B ml/prototypes.py` in the prepared environment. Compare stdout to
[the saved report](prototypes.json), including input and model hashes,
per-language metrics and cutoffs.

[The script](prototypes.py) decodes only the 52 train and 52 validation
issues. IDs join records, language groups metrics. The frozen encoder sees
only summary, newline and description for each ticket. Route text joins
team, level1 and level2 with spaces. Both use the same E5 query prefix,
masked mean pooling and L2 normalization.

1NN takes the maximum cosine per route. Centroids normalize each route's
mean training vector. Centered variants first subtract the mean over all
training tickets from each ticket vector in both splits and renormalize.
Blend normalizes the equal-weight sum of the uncentered unit centroid and
unit route text vector. Tied scores favour the first route ID in sorted order.
