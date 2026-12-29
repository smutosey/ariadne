# 068. Escalate uncertain Word TF-IDF predictions to local Qwen

Accepted for 0.2.0. Use a separate candidate with a threshold stored in its model bundle. A project can compare it against the CPU candidates on the same chronological split. Keep the existing CPU-only and full Qwen comparisons available.

Running Qwen on every issue is expensive on shared CPUs. Taking a vote on every issue would keep that cost. A fixed global threshold would obscure differences between projects and make rollback hard to reproduce. Instead, validate the cascade with the same gate used for prediction and record the number of Qwen calls. A change to the threshold creates a new candidate and requires manual activation.

Keep rule conflicts and unknown contexts for review. A failed fallback must not revive the rejected CPU suggestion. Qwen has no calibrated confidence for automatic dispatch. Keep its suggestions for human confirmation. The threshold does not authorize writes.

Revisit the chosen first stage and threshold after comparing routing errors, review rate, Qwen call rate and latency on representative held-out histories. Scheduled runs use the active bundle’s cutoff and example settings and require manual review before activation.
