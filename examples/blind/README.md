# Blind routing check

These 80 fictional tickets were written for this project using only the [Northstar route catalog](../northstar/routes.json) for subject matter. The author did not consult training examples or prediction results during drafting. Each of the 40 routes has one Russian and one English ticket describing different situations. The tickets were shuffled before assigning IDs.

Use [issues.json](issues.json) for inference. Each array entry has an ID, a language tag and two text features, `summary` and `description`. Only the two text features should reach the classifier. Join predictions to [targets.json](targets.json) by ID after inference. The target object maps each ID to the author's intended route.

Keep this set out of training, model selection and threshold tuning. The cases exercise routing across languages and classes. They do not measure performance on real requests or cover cases requiring human review.
