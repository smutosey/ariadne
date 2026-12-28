SELECT pg_advisory_xact_lock(716549, 1);
CREATE TABLE IF NOT EXISTS ariadne.events (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_key text NOT NULL REFERENCES ariadne.projects ON DELETE CASCADE,
    recorded_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    category text NOT NULL,
    action text NOT NULL,
    actor text NOT NULL,
    details jsonb NOT NULL,
    audit_revision bigint,
    UNIQUE(project_key,audit_revision)
);
CREATE INDEX IF NOT EXISTS events_recent ON ariadne.events(project_key,id DESC);
CREATE INDEX IF NOT EXISTS events_age ON ariadne.events(recorded_at);

-- Only copy allowlisted fields. No profiles, issue bodies, credentials or hashes.
CREATE OR REPLACE FUNCTION ariadne.capture_event() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='audit' THEN
        INSERT INTO ariadne.events(project_key,recorded_at,category,action,actor,details,audit_revision)
        SELECT NEW.project_key,NEW.recorded_at,
            CASE WHEN NEW.action IN ('seed','save') THEN 'settings' ELSE 'model' END,
            NEW.action,NEW.actor,jsonb_build_object('revision',NEW.revision,'model',NEW.model,
                'artifact',CASE WHEN NEW.action='trained' THEN candidate ELSE artifact END)
                || CASE WHEN NEW.changed_sections IS NOT NULL THEN jsonb_build_object('changed_sections',NEW.changed_sections)
                        WHEN NEW.action='activation_policy' THEN jsonb_build_object('policy',activation)
                        WHEN evaluation IS NOT NULL THEN jsonb_build_object('evaluation',evaluation)
                        ELSE '{}'::jsonb END,NEW.revision
        FROM ariadne.projects WHERE project_key=NEW.project_key;
    ELSIF TG_TABLE_NAME='accounts' THEN
        -- Only the local administrator can provision users and tokens via this API.
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'access','account.'||lower(TG_OP),'admin',
            jsonb_build_object('account',NEW.username,'enabled',NEW.enabled,
                'previous_role',OLD.roles->project_key,'role',NEW.roles->project_key)
        FROM ariadne.projects WHERE OLD.roles ? project_key OR NEW.roles ? project_key;
    ELSIF TG_TABLE_NAME='api_tokens' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT project_key,'access',CASE WHEN TG_OP='DELETE' THEN 'token.revoke' ELSE 'token.issue' END,
            'admin', jsonb_build_object('id',COALESCE(NEW.id,OLD.id),'scopes',COALESCE(NEW.scopes,OLD.scopes),
            'expires',COALESCE(NEW.expires_at,OLD.expires_at))
        FROM ariadne.projects WHERE project_key=ANY(COALESCE(NEW.projects,OLD.projects));
    ELSIF TG_TABLE_NAME='imports' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        SELECT NEW.project_key,'issue','classified','system',jsonb_build_object(
            'issue',NEW.issue_id,'decision',NEW.result->'decision','revision',NEW.result->'revision',
            'route',NEW.result->'route',
            'model',CASE WHEN to_jsonb(revision)=NEW.result->'revision' THEN active END,
            'artifact',CASE WHEN to_jsonb(revision)=NEW.result->'revision' THEN artifact END)
        FROM ariadne.projects WHERE project_key=NEW.project_key;
    ELSIF TG_TABLE_NAME='schedules' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES(NEW.project_key,'settings','schedule.'||NEW.kind,NEW.edited_by,
            jsonb_build_object('cron',NEW.cron,'timezone',NEW.timezone,'enabled',NEW.due_at IS NOT NULL));
    ELSIF TG_TABLE_NAME='schedule_runs' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES(NEW.project_key,'job',NEW.kind||'.'||NEW.status,NEW.actor,
            jsonb_build_object('run',NEW.id,'planned_at',NEW.planned_at));
    ELSIF TG_TABLE_NAME='search_settings' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES(NEW.project_key,'settings','index.polling',COALESCE(to_jsonb(NEW)->>'edited_by','unknown'),
            jsonb_build_object('polling',NEW.polling,'mode',NEW.mode));
    ELSIF TG_TABLE_NAME='search_index' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES(NEW.project_key,'index','refresh',NEW.actor,
            jsonb_build_object('model',NEW.model,'artifact',NEW.artifact,'changed',NEW.changed,'removed',NEW.removed));
    ELSIF TG_TABLE_NAME='feedback' THEN
        INSERT INTO ariadne.events(project_key,category,action,actor,details)
        VALUES(NEW.project_key,'issue','feedback.'||NEW.status,COALESCE(NEW.reviewer,NEW.actor),
            jsonb_build_object('issue',NEW.issue_id,'route',NEW.route));
    END IF;
    RETURN NULL;
END $$;

CREATE OR REPLACE TRIGGER capture AFTER INSERT ON ariadne.audit FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE ON ariadne.accounts FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR DELETE ON ariadne.api_tokens FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER UPDATE OF result ON ariadne.imports FOR EACH ROW WHEN (NEW.result IS NOT NULL) EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE OF revision ON ariadne.schedules FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE OF status ON ariadne.schedule_runs FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE ON ariadne.search_settings FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE ON ariadne.search_index FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
DO $$ BEGIN
    IF to_regclass('ariadne.feedback') IS NOT NULL THEN
        CREATE OR REPLACE TRIGGER capture AFTER INSERT OR UPDATE OF status ON ariadne.feedback FOR EACH ROW EXECUTE FUNCTION ariadne.capture_event();
    END IF;
END $$;
INSERT INTO ariadne.events(project_key,recorded_at,category,action,actor,details,audit_revision)
SELECT project_key,recorded_at,CASE WHEN action IN ('seed','save') THEN 'settings' ELSE 'model' END,
    action,actor,jsonb_build_object('revision',revision,'model',model)
        || CASE WHEN changed_sections IS NULL THEN '{}'::jsonb
                ELSE jsonb_build_object('changed_sections',changed_sections) END,revision
FROM ariadne.audit ORDER BY recorded_at ON CONFLICT DO NOTHING;
