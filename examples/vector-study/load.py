"""Use only in a fresh, disposable local cluster."""
import http.client
import json
import subprocess

http = http.client.HTTPConnection("127.0.0.1", 56333, timeout=60)


def api(method, suffix, body=None):
    http.request(method, "/collections/ns_study" + suffix, body,
                 {"Content-Type": "application/json"})
    response = http.getresponse()
    data = json.loads(response.read())
    if response.status != 200:
        raise RuntimeError(data)
    return data["result"]


if __name__ == "__main__":
    subprocess.run(["psql", "-X", "-v", "ON_ERROR_STOP=1"], check=True, input=r"""
CREATE EXTENSION IF NOT EXISTS vector;
CREATE TABLE ns_study(id int primary key, cls int, ok int, v vector(384));
ALTER TABLE ns_study ALTER COLUMN v SET STORAGE PLAIN;
\copy ns_study FROM PROGRAM 'head -50000 vectors.txt' DELIMITER '|'
CREATE INDEX ON ns_study(cls);
ANALYZE ns_study;
""", text=True)
    api("PUT", "", '{"vectors":{"size":384,"distance":"Dot"},'
        '"optimizers_config":{"indexing_threshold":0},"shard_number":1}')
    for name in ("cls", "ok"):
        api("PUT", "/index?wait=true",
            json.dumps(dict(field_name=name, field_schema="integer")))
    with open("vectors.txt") as f:
        batch = []
        for i in range(1, 50001):
            _, cls, ok, v = next(f).strip().split("|")
            batch.append('{"id":%d,"payload":{"cls":%s,"ok":%s},"vector":%s}'
                         % (i, cls, ok, v))
            if len(batch) == 256 or i == 50000:
                api("PUT", "/points?wait=true", '{"points":[' + ",".join(batch) + ']}')
                batch.clear()
    print(api("GET", "")["points_count"])
