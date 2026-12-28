CREATE TABLE ariadne.routing_global (
    singleton boolean PRIMARY KEY CHECK(singleton),
    enabled boolean NOT NULL DEFAULT false,
    epoch bigint NOT NULL DEFAULT 1
);
INSERT INTO ariadne.routing_global(singleton) VALUES(true);
CREATE TABLE ariadne.routing_settings (
    project_key text PRIMARY KEY REFERENCES ariadne.projects ON DELETE CASCADE,
    revision bigint NOT NULL,
    policy jsonb NOT NULL
);
ALTER TABLE ariadne.imports
    ADD COLUMN routing_epoch bigint,
    ADD COLUMN routing_revision bigint,
    ADD COLUMN routing_intent jsonb,
    ADD COLUMN routing_outcome jsonb,
    ADD COLUMN routed_at timestamptz;
CREATE INDEX routing_pending ON ariadne.imports(issue_id) WHERE routing_intent IS NOT NULL;
CREATE INDEX routing_recent ON ariadne.imports(project_key,routed_at DESC) WHERE routed_at IS NOT NULL;

CREATE FUNCTION ariadne.reset_routing() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE ariadne.routing_settings SET policy='{}', revision=revision+1 WHERE project_key=NEW.project_key;
    RETURN NEW;
END $$;
CREATE TRIGGER reset_routing AFTER UPDATE OF profile ON ariadne.projects
    FOR EACH ROW WHEN (OLD.profile IS DISTINCT FROM NEW.profile) EXECUTE FUNCTION ariadne.reset_routing();
INSERT INTO ariadne.migrations(version) VALUES(4);
