# Model experiments

Use a synthetic project in **Models → Experiments**. New training runs and paired comparisons appear in **Run history**. The latest 50 are visible. PostgreSQL keeps older runs until the database is removed or maintained separately. Only aggregate experiment data is recorded here. Model artifacts still contain training examples and require private storage.

## Train a challenger

1. Activate a baseline using **Train models** and **Activate**. For a first comparison, choose Word TF-IDF. A baseline created before schema 10 needs retraining and manual activation because its validation inputs cannot be verified.
2. Select **Advanced settings**. Try minimum document frequency 1, confidence quantile 0.5 and Hybrid TF-IDF enabled.
3. Choose **Train candidate**. This fits Word and Char TF-IDF and optionally the hybrid on CPU. It replaces a pending bundle, skips Qwen in the UI and always waits for manual activation. This CPU experiment combines word and character features. The [Word TF-IDF and Qwen cascade](MODELS.md#hybrid-classification) is a separate choice in the main training flow. See the [activation policy](GUIDE.md#model-activation).
4. **Reuse TF-IDF settings** copies the recorded TF-IDF controls into the form. It does not restore old data. Check the dataset and label revisions. History for new runs starts at the upgrade.

Minimum document frequency counts distinct training documents containing each term. Higher values remove rare terms and can empty the vocabulary. The confidence quantile sets a cutoff using calibration examples. The hybrid encodes words and character trigrams as distinct features in one normalized vector. It is an optional candidate. Activate it manually or use Roll back to restore the previous version.

## Compare fixed models

In the simulator, add new synthetic resolved issues with expected routing fields. Use different text from training. Return to **Models**, choose a challenger and click **Compare on new issues**. Both versions use their own frozen feature encoders, thresholds and training histories. The live search index, current rules and routing switches are outside the comparison.

Only matching resolved issues with creation times strictly later than both datasets qualify. IDs seen in either training or validation and normalized text duplicates are excluded. The first chronological occurrence of a repeated new text wins. The time limit is based on issue creation dates, not the wall-clock time of training. Paraphrases can still overlap. Repeating the test on the same data is a reproducibility check. Reserve fresh data after changing settings in response to a score.

Accuracy and macro F1 evaluate the top prediction before review thresholds. Coverage and accepted precision describe actual suggestions. **Route evidence** reports the lower 95% Wilson precision bound after review thresholds. The existing 40-prediction and 90% lower-bound rule is advisory. It never grants write permission.

For search, annotate new validation queries through the relevance editor after adding issues. All reference IDs for a judged query must occur in both frozen training histories. Hit@3 checks the first three raw hits. MRR uses the final filtered recommendations. No judgments means unavailable metrics. The history identifies each artifact and the shared dataset digest. A new comparison does not activate a model.

## Cross-project trial

As installation admin open **Advanced settings → Cross-project experiment**. Choose a second configured project with identical ordered features and explicitly map the desired routes. Keep unrelated routes excluded. Compare training sets using the same TF-IDF settings and target validation examples. The source contributes only mapped training rows created before target validation, excluding repeated text from either set. A fully duplicated source gives no usable rows. This trial runs in memory and returns aggregate results to the administrator. It does not persist either model, a shared index or a history record.

## Qwen data

On synthetic STD and LAB the administrator can choose **Export Qwen training data**. This is a private local JSON file containing examples and labels for the [LoRA workflow](../ml/LORA.md). Keep it outside Git. The exporter rejects more than 500 issues and applies the trainer's prompt budget and duplicate checks. The browser does not start a GPU job. Qwen and LoRA validation scores can appear in standard run history. The paired test is restricted to TF-IDF.

## Reproduce the Northstar check

From the repository root in Bash, with the pinned Rust toolchain installed

~~~bash
printf '%s\n' '{"min_df":1,"quantile":0.5,"hybrid":true}' | cargo run --quiet --locked --bin ariadne -- experiment examples/northstar examples/blind
~~~

Compare the [aggregate output](../ml/experiment-results.json) with the same splits. Selection uses validation macro F1. The existing test and blind datasets have been measured before. These checks do not estimate accuracy on a new organization's tickets.

For an end-to-end check, use a fresh disposable CPU installation with webhooks and a local port above 10000. Set ARIADNE_TEST_PORT and ARIADNE_ADMIN_PASSWORD for that installation. Run these once in order, with Chrome and the frontend dependencies available.

~~~sh
python3 -B deploy/check_experiments.py
node frontend/tests/experiments.mjs
~~~

The scripts create synthetic issues and an account, change model versions and save judgments. Use fresh volumes for each repetition.
