CREATE TABLE ariadne.relevance (
    project_key text PRIMARY KEY REFERENCES ariadne.projects ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    snapshot text NOT NULL,
    pairs jsonb NOT NULL
);
INSERT INTO ariadne.migrations(version) VALUES(5);
