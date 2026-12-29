# 069. Describe routes in the project profile

Accepted for 0.2.0. Opaque routing IDs give a local language model little evidence about ownership. Renaming IDs would break existing rules and mappings. A separate dictionary service would add another deployment dependency and a second revision to reconcile.

Store optional route_metadata by canonical route ID alongside routes. Use the same profile revision, validation, permissions and save semantics as other settings. Keep the text out of Jira output fields and ticket features. Give Qwen a bounded catalog with each description encoded as data. Include it in prompt compatibility checks for LoRA. Projects without metadata retain their previous prompt format. Audit only the changed section name.

Revisit independent revisions if frequent edits make rebuilding candidates too costly. Consider a shortlist if representative catalogs regularly exceed the local context budget. Measure quality on unseen cases before changing defaults.
