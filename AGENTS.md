# Project rules

- Use English for the public README, code, CLI and examples. Prepare English contributor documentation before publication.
- Start with README.md and docs/PLAN.md. Pick a task with an acceptance criterion. Record agreed scope changes in the plan. Document significant decisions in docs/decisions/ with reasons, alternatives and conditions for reconsideration.
- Write original implementations, prioritizing Rust. Justify other technologies under decision 028. Keep third-party archives, confidential code, private settings, certificates, weights and real tickets out of the project, tests, commits and external services. Even anonymized exports require confirmation of the right to use them.
- Use synthetic test data. Supply deployment secrets through the environment. Never log ticket text, authors or tokens. Inspect the diff before committing.
- Keep the core independent of Jira, networks and any particular model. Project, field and option identifiers belong in profiles. Return review with a reason for unknown or conflicting contexts. Disable Jira writes by default.
- Verify identical feature preparation during training and prediction. Claim improvements only after reproducible comparisons on held-out data.
- When Cargo.toml exists, run cargo fmt --check, cargo clippy --workspace --all-targets -- -D warnings and cargo test --workspace. Check documentation links and parse examples. Record results, limitations and the next step.
- Publication, sending data externally and writing to live Jira each require a separate instruction from the owner.
- For changes in application behavior, involve an independent QA agent to check workflows, permissions and regressions. For UI changes also involve a UI/UX agent. Exercise success and failure paths in a browser on wide and narrow screens, check localization and preservation of user input. Fix issues and repeat the affected checks. Report unavailable checks explicitly.
- Update CHANGELOG.md in the same change as every user-facing feature, fix, compatibility change or operational change. Write in English under Unreleased, group entries by impact and state any required upgrade steps. For internal-only work, record why no changelog entry is needed in the change summary.
- Before a release, compare the complete diff against the previous tag with CHANGELOG.md. Check defaults, breaking changes, known limits and upgrade instructions. Move the reviewed entries to a dated, linked version, keep an Unreleased section and use the same release notes on GitHub. Do not tag or publish until the changelog is complete.
