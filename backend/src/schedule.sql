SELECT pg_advisory_xact_lock(716549, 1);
CREATE TABLE IF NOT EXISTS ariadne.schedules (
    project_key text REFERENCES ariadne.projects(project_key),
    kind text CHECK (kind IN ('train','index')),
    cron text NOT NULL,
    timezone text NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    edited_by text NOT NULL,
    -- NULL means disabled. UTC instants are independent of the database timezone.
    due_at timestamptz,
    PRIMARY KEY (project_key, kind)
);

CREATE TABLE IF NOT EXISTS ariadne.schedule_runs (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_key text NOT NULL REFERENCES ariadne.projects(project_key),
    kind text NOT NULL CHECK (kind IN ('train','index')),
    actor text NOT NULL,
    planned_at timestamptz,
    requested_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    status text NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued','running','succeeded','failed')),
    lease_until timestamptz,
    -- Manual requests have NULL planned_at and do not occupy a cron slot.
    UNIQUE (project_key, kind, planned_at)
);
CREATE INDEX IF NOT EXISTS schedule_recent ON ariadne.schedule_runs(project_key, kind, id DESC);
CREATE INDEX IF NOT EXISTS schedule_pending ON ariadne.schedule_runs(id)
    WHERE status IN ('queued','running');
