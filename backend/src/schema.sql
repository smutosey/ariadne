-- Version 2. Run inside the startup transaction after acquiring the migration lock.
CREATE TABLE IF NOT EXISTS ariadne.projects (
    project_key text PRIMARY KEY CHECK (btrim(project_key) <> ''),
    profile jsonb NOT NULL,
    revision bigint NOT NULL DEFAULT 1 CHECK (revision > 0),
    active text CHECK (btrim(active) <> ''),
    artifact text CHECK (btrim(artifact) <> ''),
    CHECK ((active IS NULL) = (artifact IS NULL))
);

-- Deliberately omit the profile, HTTP payload, issue text and credentials.
CREATE TABLE IF NOT EXISTS ariadne.audit (
    project_key text NOT NULL REFERENCES ariadne.projects(project_key),
    revision bigint NOT NULL,
    actor text NOT NULL,
    action text NOT NULL CHECK (action IN ('seed', 'save', 'trained', 'activate')),
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (project_key, revision)
);

-- Existing active versions stay live until explicitly replaced.
ALTER TABLE ariadne.projects
    ADD COLUMN IF NOT EXISTS candidate text CHECK (btrim(candidate) <> ''),
    ADD COLUMN IF NOT EXISTS previous text CHECK (btrim(previous) <> ''),
    ADD COLUMN IF NOT EXISTS previous_model text CHECK (
        btrim(previous_model) <> '' AND (previous_model IS NULL) = (previous IS NULL)
    );

-- Replace the v1 action constraint only once, without rechecking all audit rows
-- on subsequent connections.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM information_schema.columns
        WHERE table_schema = 'ariadne' AND table_name = 'audit' AND column_name = 'model') THEN
        ALTER TABLE ariadne.audit
            ADD COLUMN IF NOT EXISTS model text CHECK (btrim(model) <> ''),
            DROP CONSTRAINT IF EXISTS audit_action_check,
            ADD CONSTRAINT audit_action_check CHECK (
                action IN ('seed', 'save', 'trained', 'activate', 'rollback')
            );
    END IF;
END $$;

-- One Jira installation per deployment. Only "created" events enter this queue.
-- Never drop completed rows when pruning the audit log: they deduplicate events.
CREATE TABLE IF NOT EXISTS ariadne.imports (
    issue_id text PRIMARY KEY CHECK (btrim(issue_id) <> ''),
    project_key text NOT NULL REFERENCES ariadne.projects(project_key),
    received_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    attempt bigint NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    lease_until timestamptz,
    result jsonb,
    CHECK ((attempt = 0 AND lease_until IS NULL AND result IS NULL)
        OR (attempt > 0 AND (lease_until IS NULL) <> (result IS NULL)))
);

CREATE INDEX IF NOT EXISTS imports_pending
    ON ariadne.imports (project_key, received_at, issue_id) WHERE result IS NULL;
