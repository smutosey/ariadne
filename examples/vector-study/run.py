from load import api, http
import time
import subprocess
import sys
from pathlib import Path


def wait_ready(indexed):
    for _ in range(300):
        info = api("GET", "")
        if info["status"] == "green" and (not indexed or info["indexed_vectors_count"] >= 49000):
            return
        time.sleep(1)
    raise RuntimeError(info)


def measure(name):
    subprocess.run([sys.executable, "-B", Path(__file__).with_name("measure.py"), name],
                   check=True)


api("PATCH", "", '{"optimizers_config":{"indexing_threshold":0}}')
wait_ready(False)
measure("exact")
api("PATCH", "", '{"optimizers_config":{"indexing_threshold":1000},'
    '"hnsw_config":{"m":16,"ef_construct":100,"full_scan_threshold":1000}}')
subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1", "-c",
                "CREATE INDEX ns_graph ON ns_study USING hnsw (v vector_ip_ops) "
                "WITH (m=16, ef_construction=100)"], check=True)
http.close()
wait_ready(True)
measure("indexed")
