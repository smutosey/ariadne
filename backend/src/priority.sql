ALTER TABLE ariadne.imports
    ADD COLUMN priority integer NOT NULL DEFAULT 1 CHECK (priority BETWEEN 0 AND 2),
    ADD COLUMN priority_revision bigint NOT NULL DEFAULT 0;
-- A bounded head start for urgent work. UTC keeps the expression independent of DST.
CREATE INDEX imports_ready ON ariadne.imports (
    project_key, ((received_at AT TIME ZONE 'UTC') - priority * INTERVAL '5 minutes'),
    received_at, issue_id
) WHERE result IS NULL AND failed_at IS NULL AND cycle_attempt < 3;
INSERT INTO ariadne.migrations(version) VALUES(8);
