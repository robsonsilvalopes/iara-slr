-- Seleção final (Fase 5): triagens humanas e por IA sobre o texto completo dos estudos
-- incluídos na seleção inicial.
--
-- Mapa para a sincronização com a web:
--   final_screenings          <- final_screenings (nome -> name, tipo -> kind, ai_model_id ->
--                                model_id/model_name, responsavel_id -> reviewer_uuid,
--                                data -> date); number é local (ordem de criação)
--   final_screening_studies   <- final_screening_study (total_duration -> duration_ms)
--   screening_inclusion_criteria / screening_exclusion_criteria com phase = 'final'
--                             <- study_inclusion/exclusion_criteria_screening das triagens finais
--
-- Sem escopo nem calibração: a triagem final cobre todos os estudos incluídos na seleção
-- inicial, como na web.

CREATE TABLE final_screenings (
    uuid             TEXT PRIMARY KEY NOT NULL,
    -- Número da triagem final no projeto (1, 2, 3...), na ordem de criação.
    number           INTEGER NOT NULL,
    name             TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('human', 'openRouter', 'ollama')),
    model_id         TEXT,
    model_name       TEXT,
    template_uuid    TEXT REFERENCES templates (uuid),
    temperature      REAL,
    reasoning_effort TEXT CHECK (reasoning_effort IN ('none', 'minimal', 'low', 'medium', 'high')),
    reviewer_uuid    TEXT NOT NULL REFERENCES reviewers (uuid),
    date             TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    updated_by       TEXT,
    deleted_at       TEXT,
    server_rev       INTEGER
) STRICT;

CREATE TABLE final_screening_studies (
    uuid             TEXT PRIMARY KEY NOT NULL,
    screening_uuid   TEXT NOT NULL REFERENCES final_screenings (uuid),
    study_uuid       TEXT NOT NULL REFERENCES studies (uuid),
    status           INTEGER CHECK (status IN (0, 1)),
    input_ai         TEXT,
    output_ai        TEXT,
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

CREATE UNIQUE INDEX final_screening_studies_unique
    ON final_screening_studies (screening_uuid, study_uuid) WHERE deleted_at IS NULL;
CREATE INDEX final_screening_studies_study ON final_screening_studies (study_uuid);
