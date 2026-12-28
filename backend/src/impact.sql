CREATE TABLE ariadne.time_studies (
    project_key text PRIMARY KEY REFERENCES ariadne.projects ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    sample jsonb,
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
INSERT INTO ariadne.migrations(version) VALUES(6);
