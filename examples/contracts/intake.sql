-- PostgreSQL design probe. Run in an isolated test session.
BEGIN;

CREATE TEMP TABLE intake (
  instance_id TEXT NOT NULL,
  issue_id TEXT NOT NULL,
  project_id TEXT NOT NULL,
  event_kind TEXT NOT NULL CHECK (event_kind = 'created'),
  state TEXT NOT NULL CHECK (state IN ('received','running','planned','done','review')),
  PRIMARY KEY (instance_id, issue_id, event_kind),
  UNIQUE (project_id, instance_id, issue_id, event_kind)
);

CREATE TEMP TABLE effect (
  project_id TEXT NOT NULL,
  instance_id TEXT NOT NULL,
  issue_id TEXT NOT NULL,
  event_kind TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('fields','comment','transition')),
  state TEXT NOT NULL CHECK (state IN ('pending','sending','confirmed','review')),
  PRIMARY KEY (instance_id, issue_id, event_kind, kind),
  FOREIGN KEY (project_id, instance_id, issue_id, event_kind)
    REFERENCES intake (project_id, instance_id, issue_id, event_kind)
);

-- Webhook, overlapping poll and a delayed webhook for the same issue.
INSERT INTO intake VALUES
  ('local','100','STD','created','received'),
  ('local','100','STD','created','received'),
  ('local','100','STD','created','received')
ON CONFLICT (instance_id, issue_id, event_kind) DO NOTHING;

-- Simulate claiming the next job in this session.
WITH candidate AS (
  SELECT instance_id, issue_id, event_kind FROM intake
  WHERE state='received' ORDER BY instance_id, issue_id, event_kind
  LIMIT 1 FOR UPDATE SKIP LOCKED
)
UPDATE intake AS job SET state='running' FROM candidate AS c
WHERE (job.instance_id, job.issue_id, job.event_kind) =
      (c.instance_id, c.issue_id, c.event_kind);

UPDATE intake SET state='planned' WHERE instance_id='local' AND issue_id='100'
  AND event_kind='created' AND state='running';
INSERT INTO effect VALUES ('STD','local','100','created','comment','pending');


-- A lost response leaves the action in sending. Never send it again blindly.
UPDATE effect SET state='sending' WHERE instance_id='local' AND issue_id='100'
  AND event_kind='created' AND kind='comment' AND state='pending';
SELECT count(*) AS jobs FROM intake;
SELECT count(*) AS ready_to_send FROM effect WHERE state='pending';
SELECT count(*) AS needs_reconciliation FROM effect WHERE state='sending';
ROLLBACK;
