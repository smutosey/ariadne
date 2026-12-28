# Northstar iteration and regularization study

The [recorded run](tuning.json) compares iteration limits and regularization on synthetic tickets. Increasing the limit from 100 to 1,000 left the predicted validation labels unchanged on the 52 examples in this run. A larger training budget alone does not establish better generalization.

Inspect the [Rust experiment](../backend/examples/tune.rs) and reproduce it with `cargo run --locked --release --example tune`. Keep validation and final test results separate. See [model evaluation](../docs/ML-RESULTS.md) for limitations.
