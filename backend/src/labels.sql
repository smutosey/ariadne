-- Append-only decisions. No issue bodies or request payloads.
CREATE TABLE ariadne.label_reviews (
    project_key text NOT NULL REFERENCES ariadne.projects ON DELETE CASCADE,
    version bigint NOT NULL CHECK (version > 0),
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    issue_id text NOT NULL,
    fingerprint text NOT NULL,
    action text NOT NULL CHECK (action IN ('approve','correct','quarantine','reset')),
    route text,
    CHECK ((route IS NOT NULL) = (action='correct')),
    PRIMARY KEY (project_key,version)
);
CREATE INDEX label_current ON ariadne.label_reviews(project_key, issue_id, version DESC);
INSERT INTO ariadne.migrations(version) VALUES(11);
