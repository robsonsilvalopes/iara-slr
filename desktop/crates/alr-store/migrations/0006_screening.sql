-- Seleção inicial e calibração por amostra (Fase 4).
--
-- Mapa para a sincronização com a web:
--   initial_screenings             <- initial_screenings (nome -> name, tipo -> kind,
--                                     ai_model_id -> model_id/model_name, responsavel_id ->
--                                     reviewer_uuid, data -> date, initial_calibration_id ->
--                                     calibration_uuid); number é local (ordem de criação)
--   initial_screening_studies      <- initial_screening_study (total_duration -> duration_ms)
--   screening_inclusion_criteria   <- study_inclusion_criteria_screening (phase = initial/final)
--   screening_exclusion_criteria   <- study_exclusion_criteria_screening
--   initial_calibrations           <- initial_calibrations
--   initial_calibration_studies    <- initial_calibration_study
--
-- A coluna studies.initial_origin passa a aceitar 'na_bulk' (incluído com "incluir todos os
-- N/A"), como na web. O SQLite não altera um CHECK: a tabela é recriada pelo procedimento de 12
-- passos, com o rowid preservado. As migrations rodam numa conexão com as chaves estrangeiras
-- desligadas (o sqlx roda cada uma numa transação, onde o PRAGMA não tem efeito) e o
-- `foreign_key_check` confere tudo no fim.

CREATE TABLE studies_new (
    uuid                TEXT PRIMARY KEY NOT NULL,
    custom_id           TEXT NOT NULL,
    name                TEXT NOT NULL,
    year                INTEGER,
    authors             TEXT,
    document_type       TEXT,
    journal_conference  TEXT,
    tags                TEXT,
    notes               TEXT,
    doi                 TEXT,
    keywords            TEXT,
    source              TEXT,
    search_string_uuid  TEXT REFERENCES search_strings (uuid),
    abstract            TEXT,
    link                TEXT,
    registration_method TEXT,
    duplicates_status   INTEGER CHECK (duplicates_status IN (0, 1)),
    initial_status      INTEGER CHECK (initial_status IN (0, 1)),
    initial_origin      TEXT CHECK (initial_origin IN ('human', 'ai', 'review', 'reviewed', 'na_bulk')),
    initial_comment     TEXT,
    final_status        INTEGER CHECK (final_status IN (0, 1)),
    final_comment       TEXT,
    extraction_status   INTEGER CHECK (extraction_status IN (0, 1)),
    pdf_path            TEXT,
    md_path             TEXT,
    created_at          TEXT NOT NULL,
    updated_at          TEXT NOT NULL,
    updated_by          TEXT,
    deleted_at          TEXT,
    server_rev          INTEGER
) STRICT;

INSERT INTO studies_new (
    rowid, uuid, custom_id, name, year, authors, document_type, journal_conference, tags, notes,
    doi, keywords, source, search_string_uuid, abstract, link, registration_method,
    duplicates_status, initial_status, initial_origin, initial_comment, final_status,
    final_comment, extraction_status, pdf_path, md_path, created_at, updated_at, updated_by,
    deleted_at, server_rev
)
SELECT
    rowid, uuid, custom_id, name, year, authors, document_type, journal_conference, tags, notes,
    doi, keywords, source, search_string_uuid, abstract, link, registration_method,
    duplicates_status, initial_status, initial_origin, initial_comment, final_status,
    final_comment, extraction_status, pdf_path, md_path, created_at, updated_at, updated_by,
    deleted_at, server_rev
FROM studies;

DROP TABLE studies;
ALTER TABLE studies_new RENAME TO studies;

CREATE INDEX studies_custom_id ON studies (custom_id);
CREATE INDEX studies_search_string ON studies (search_string_uuid);

-- Uma por projeto (a regra fica no código, como o `unique(project_id)` da web).
CREATE TABLE initial_calibrations (
    uuid                    TEXT PRIMARY KEY NOT NULL,
    sample_fraction         REAL NOT NULL,
    seed                    INTEGER NOT NULL,
    created_by              TEXT REFERENCES reviewers (uuid),
    -- A configuração liberada para o resto, quem confirmou e a avaliação naquele momento.
    approved_screening_uuid TEXT,
    approved_by             TEXT REFERENCES reviewers (uuid),
    approved_at             TEXT,
    approval                TEXT CHECK (approval IS NULL OR json_valid(approval)),
    -- Última consolidação das decisões da IA no resto.
    consolidated_by         TEXT REFERENCES reviewers (uuid),
    consolidated_at         TEXT,
    consolidation           TEXT CHECK (consolidation IS NULL OR json_valid(consolidation)),
    created_at              TEXT NOT NULL,
    updated_at              TEXT NOT NULL,
    updated_by              TEXT,
    deleted_at              TEXT,
    server_rev              INTEGER
) STRICT;

CREATE TABLE initial_calibration_studies (
    uuid             TEXT PRIMARY KEY NOT NULL,
    calibration_uuid TEXT NOT NULL REFERENCES initial_calibrations (uuid),
    study_uuid       TEXT NOT NULL REFERENCES studies (uuid),
    -- Ordem do estudo no sorteio (1 = o primeiro sorteado).
    position         INTEGER NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    updated_by       TEXT,
    deleted_at       TEXT,
    server_rev       INTEGER
) STRICT;

CREATE UNIQUE INDEX initial_calibration_studies_unique
    ON initial_calibration_studies (calibration_uuid, study_uuid) WHERE deleted_at IS NULL;

CREATE TABLE initial_screenings (
    uuid             TEXT PRIMARY KEY NOT NULL,
    -- Número da triagem no projeto (1, 2, 3...), na ordem de criação.
    number           INTEGER NOT NULL,
    name             TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('human', 'openRouter', 'ollama')),
    -- O modelo como estava em "Meus modelos" quando a triagem foi criada.
    model_id         TEXT,
    model_name       TEXT,
    template_uuid    TEXT REFERENCES templates (uuid),
    temperature      REAL,
    reasoning_effort TEXT CHECK (reasoning_effort IN ('none', 'minimal', 'low', 'medium', 'high')),
    scope            TEXT NOT NULL DEFAULT 'all' CHECK (scope IN ('all', 'sample', 'rest')),
    calibration_uuid TEXT REFERENCES initial_calibrations (uuid),
    reviewer_uuid    TEXT NOT NULL REFERENCES reviewers (uuid),
    date             TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    updated_by       TEXT,
    deleted_at       TEXT,
    server_rev       INTEGER
) STRICT;

-- A decisão de uma triagem para um estudo e, nas triagens por IA, o prompt, a resposta bruta,
-- o tempo, os tokens e o custo.
CREATE TABLE initial_screening_studies (
    uuid             TEXT PRIMARY KEY NOT NULL,
    screening_uuid   TEXT NOT NULL REFERENCES initial_screenings (uuid),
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

CREATE UNIQUE INDEX initial_screening_studies_unique
    ON initial_screening_studies (screening_uuid, study_uuid) WHERE deleted_at IS NULL;
CREATE INDEX initial_screening_studies_study ON initial_screening_studies (study_uuid);

-- Critérios marcados num estudo por uma triagem (humana ou da IA, notas 6 e 7). A seleção
-- final (Fase 5) usa as mesmas tabelas com phase = 'final'.
CREATE TABLE screening_inclusion_criteria (
    uuid           TEXT PRIMARY KEY NOT NULL,
    phase          TEXT NOT NULL CHECK (phase IN ('initial', 'final')),
    screening_uuid TEXT NOT NULL,
    study_uuid     TEXT NOT NULL REFERENCES studies (uuid),
    criterion_uuid TEXT NOT NULL REFERENCES inclusion_criteria (uuid),
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT,
    deleted_at     TEXT,
    server_rev     INTEGER
) STRICT;

CREATE UNIQUE INDEX screening_inclusion_criteria_unique
    ON screening_inclusion_criteria (screening_uuid, study_uuid, criterion_uuid)
    WHERE deleted_at IS NULL;

CREATE TABLE screening_exclusion_criteria (
    uuid           TEXT PRIMARY KEY NOT NULL,
    phase          TEXT NOT NULL CHECK (phase IN ('initial', 'final')),
    screening_uuid TEXT NOT NULL,
    study_uuid     TEXT NOT NULL REFERENCES studies (uuid),
    criterion_uuid TEXT NOT NULL REFERENCES exclusion_criteria (uuid),
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT,
    deleted_at     TEXT,
    server_rev     INTEGER
) STRICT;

CREATE UNIQUE INDEX screening_exclusion_criteria_unique
    ON screening_exclusion_criteria (screening_uuid, study_uuid, criterion_uuid)
    WHERE deleted_at IS NULL;
