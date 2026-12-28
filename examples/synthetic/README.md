# Offline routing sample

These are fictional support requests written for this project. The project key is DEMO. No Jira connection is required to read the files.

- [issues.json](issues.json) contains 54 requests. Feed only the summary and description under `features` to the model. The ID joins records, the timestamp orders them, and the language tag is for evaluation.
- [targets.json](targets.json) maps each ID to the expected route and split. Use training labels to fit a classifier, validation labels to tune it and test labels only for the final check.
- [routes.json](routes.json) maps route IDs to a team and two levels of routing. These are sample labels for one fictional project.

Each chronological split contains one example per route and language group. Six routes × three language groups × three splits gives 54 requests. For historical search use only earlier records and exclude the query itself. Relevance judgements are not provided.

Use the sample to check input handling and label mapping. The small, deliberately balanced sample cannot establish production accuracy.
