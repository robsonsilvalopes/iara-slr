-- Extração de dados e avaliação de qualidade (Fase 6), sobre os estudos incluídos na seleção
-- final.
--
-- Mapa para a sincronização com a web:
--   extraction_fields           <- extraction_data (custom_id, name, value, note)
--   extractions                 <- extractions (nome -> name, tipo -> kind, ai_model_id ->
--                                  model_id/model_name, responsavel_id -> reviewer_uuid,
--                                  data -> date); number é local (ordem de criação)
--   extraction_studies          <- extraction_study (total_duration -> duration_ms; evidence com
--                                  o uuid do campo no lugar do id)
--   extraction_values           <- study_extraction_data
--   quality_assessments         <- quality_assessments (type -> kind, responsible_id ->
--                                  reviewer_uuid)
--   quality_assessment_studies  <- quality_assessment_study (evidence com o uuid da questão)
--   quality_scores              <- study_quality_scores
--
-- As questões de qualidade já existem desde a migration 0002.

CREATE TABLE extraction_fields (
    uuid       TEXT PRIMARY KEY NOT NULL,
    custom_id  TEXT NOT NULL,
    name       TEXT NOT NULL,
    -- O que responder (tipo ou formato esperado); vai para o prompt.
    value      TEXT,
    note       TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT,
    deleted_at TEXT,
    server_rev INTEGER
) STRICT;

CREATE TABLE extractions (
    uuid          TEXT PRIMARY KEY NOT NULL,
    number        INTEGER NOT NULL,
    name          TEXT NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('human', 'openRouter', 'ollama')),
    model_id      TEXT,
    model_name    TEXT,
    template_uuid TEXT REFERENCES templates (uuid),
    temperature   REAL,
    reviewer_uuid TEXT NOT NULL REFERENCES reviewers (uuid),
    date          TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    updated_by    TEXT,
    deleted_at    TEXT,
    server_rev    INTEGER
) STRICT;

CREATE TABLE extraction_studies (
    uuid             TEXT PRIMARY KEY NOT NULL,
    extraction_uuid  TEXT NOT NULL REFERENCES extractions (uuid),
    study_uuid       TEXT NOT NULL REFERENCES studies (uuid),
    input_ai         TEXT,
    output_ai        TEXT,
    -- {"<uuid do campo>": ["trecho", ...]}
    evidence         TEXT,
    duration_ms      INTEGER,
    input_tokens     INTEGER,
    output_tokens    INTEGER,
    reasoning_tokens INTEGER,
    total_tokens     INTEGER,
    cost             REAL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    updated_by       TEXT,
    deleted_at       TEXT,
    server_rev       INTEGER
) STRICT;

CREATE UNIQUE INDEX extraction_studies_unique
    ON extraction_studies (extraction_uuid, study_uuid) WHERE deleted_at IS NULL;
CREATE INDEX extraction_studies_study ON extraction_studies (study_uuid);

CREATE TABLE extraction_values (
    uuid            TEXT PRIMARY KEY NOT NULL,
    extraction_uuid TEXT NOT NULL REFERENCES extractions (uuid),
    study_uuid      TEXT NOT NULL REFERENCES studies (uuid),
    field_uuid      TEXT NOT NULL REFERENCES extraction_fields (uuid),
    value           TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    updated_by      TEXT,
    deleted_at      TEXT,
    server_rev      INTEGER
) STRICT;

CREATE UNIQUE INDEX extraction_values_unique
    ON extraction_values (extraction_uuid, study_uuid, field_uuid) WHERE deleted_at IS NULL;
CREATE INDEX extraction_values_study ON extraction_values (study_uuid);
CREATE INDEX extraction_values_field ON extraction_values (field_uuid);

CREATE TABLE quality_assessments (
    uuid          TEXT PRIMARY KEY NOT NULL,
    number        INTEGER NOT NULL,
    name          TEXT NOT NULL,
    kind          TEXT NOT NULL CHECK (kind IN ('human', 'openRouter', 'ollama')),
    model_id      TEXT,
    model_name    TEXT,
    template_uuid TEXT REFERENCES templates (uuid),
    temperature   REAL,
    reviewer_uuid TEXT NOT NULL REFERENCES reviewers (uuid),
    date          TEXT NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    updated_by    TEXT,
    deleted_at    TEXT,
    server_rev    INTEGER
) STRICT;

CREATE TABLE quality_assessment_studies (
    uuid             TEXT PRIMARY KEY NOT NULL,
    assessment_uuid  TEXT NOT NULL REFERENCES quality_assessments (uuid),
    study_uuid       TEXT NOT NULL REFERENCES studies (uuid),
    input_ai         TEXT,
    output_ai        TEXT,
    -- {"<uuid da questão>": ["trecho", ...]}
    evidence         TEXT,
    duration_ms      INTEGER,
    input_tokens     INTEGER,
    output_tokens    INTEGER,
    reasoning_tokens INTEGER,
    total_tokens     INTEGER,
    cost             REAL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    updated_by       TEXT,
    deleted_at       TEXT,
    server_rev       INTEGER
) STRICT;

CREATE UNIQUE INDEX quality_assessment_studies_unique
    ON quality_assessment_studies (assessment_uuid, study_uuid) WHERE deleted_at IS NULL;
CREATE INDEX quality_assessment_studies_study ON quality_assessment_studies (study_uuid);

CREATE TABLE quality_scores (
    uuid            TEXT PRIMARY KEY NOT NULL,
    assessment_uuid TEXT NOT NULL REFERENCES quality_assessments (uuid),
    study_uuid      TEXT NOT NULL REFERENCES studies (uuid),
    question_uuid   TEXT NOT NULL REFERENCES quality_questions (uuid),
    score           REAL,
    justification   TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    updated_by      TEXT,
    deleted_at      TEXT,
    server_rev      INTEGER
) STRICT;

CREATE UNIQUE INDEX quality_scores_unique
    ON quality_scores (assessment_uuid, study_uuid, question_uuid) WHERE deleted_at IS NULL;
CREATE INDEX quality_scores_study ON quality_scores (study_uuid);
CREATE INDEX quality_scores_question ON quality_scores (question_uuid);
