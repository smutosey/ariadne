-- Version 3. Preserve a monotonically increasing attempt across manual retries.
CREATE TABLE ariadne.shadow_settings (
    project_key text PRIMARY KEY REFERENCES ariadne.projects ON DELETE CASCADE,
    enabled boolean NOT NULL
);
ALTER TABLE ariadne.imports
    DROP CONSTRAINT IF EXISTS imports_check,
    ADD COLUMN route_catalog jsonb,
    ADD COLUMN shadow boolean NOT NULL DEFAULT false,
    ADD COLUMN completed_at timestamptz,
    ADD COLUMN cycle_attempt integer NOT NULL DEFAULT 0 CHECK (cycle_attempt BETWEEN 0 AND 3),
    ADD COLUMN failed_at timestamptz,
    ADD COLUMN retry_at timestamptz,
    ADD COLUMN last_error text,
    ADD COLUMN attempt_log jsonb NOT NULL DEFAULT '[]',
    ADD CONSTRAINT import_state CHECK (num_nonnulls(result, lease_until, failed_at, retry_at) <= 1);
-- Existing leased jobs count as the first attempt of their current cycle.
UPDATE ariadne.imports SET cycle_attempt = 1 WHERE lease_until IS NOT NULL;
INSERT INTO ariadne.migrations(version) VALUES(3);
