# Synthetic vector search study

Use an empty Linux scratch directory and disposable, isolated services only.
Keep all generated data outside the repository. No Jira, credentials, text or model is required.
Use Python 3.14 without optimization (checks use assertions), Rust 1.93.1,
PostgreSQL 18.3 with pgvector 1.0.0, and Qdrant 1.21.0.

Point psql at a fresh database through PGHOST, PGPORT and PGDATABASE.
Use a private Unix socket, disable JIT, set shared_buffers and maintenance_work_mem
to 256MB each, and set max_parallel_workers_per_gather and max_parallel_maintenance_workers to 0.
Use a new Qdrant storage directory with telemetry off and bind only to 127.0.0.1
on HTTP port 56333. Start both servers before loading. Run as a local test user.
The loader creates the extension, table and collection ns_study.
Set STUDY to the absolute path of this example, then run in the scratch directory.

```bash
rustc --edition 2021 -O -C target-cpu=native "$STUDY/scan.rs" -o scan
python3 -B "$STUDY/prepare.py"
python3 -B "$STUDY/load.py"
python3 -B "$STUDY/run.py"
```

The runner writes exact.json and indexed.json. Modes 0, 1 and 2 mean all rows,
visibility only, and visibility plus class. Each row summarizes 50 requests after
five warmups. hits_of_150 counts shared IDs with exact Rust across all measured
top-three sets. short counts responses with fewer than three IDs.
The second pass allows planners to choose a scan even with indexes available.
Rust always scans. Repeat with fresh storage for both servers and new output paths.
Stop both servers after the run. Timings and approximate results can vary.
