-- Corpus de estudos (Fase 2).
-- Os campos em português da web ganham nomes em inglês; o mapa para a sincronização é:
--   status_duplicados_exclusao -> duplicates_status
--   status_selecao_inicial     -> initial_status      origem_selecao_inicial -> initial_origin
--   comentario_selecao_inicial -> initial_comment
--   status_selecao_final       -> final_status        comentario_selecao_final -> final_comment
--   status_extracao            -> extraction_status
--   search_string_id           -> search_string_uuid
-- Os status são 1 (incluído), 0 (excluído) ou NULL (não avaliado), como na web.
-- pdf_path e md_path são relativos à pasta do projeto (pdfs/<uuid>.pdf, markdown/<uuid>.md).

CREATE TABLE studies (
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
    initial_origin      TEXT CHECK (initial_origin IN ('human', 'ai', 'review', 'reviewed')),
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

CREATE INDEX studies_custom_id ON studies (custom_id);
CREATE INDEX studies_search_string ON studies (search_string_uuid);

-- Critérios marcados num estudo em cada fase (duplicados, seleção inicial, seleção final),
-- como `study_inclusion_criteria` e `study_exclusion_criteria` na web.
CREATE TABLE study_inclusion_criteria (
    uuid           TEXT PRIMARY KEY NOT NULL,
    study_uuid     TEXT NOT NULL REFERENCES studies (uuid),
    criterion_uuid TEXT NOT NULL REFERENCES inclusion_criteria (uuid),
    type           TEXT NOT NULL CHECK (type IN ('duplicates', 'initial', 'final')),
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT,
    deleted_at     TEXT,
    server_rev     INTEGER
) STRICT;

CREATE UNIQUE INDEX study_inclusion_criteria_unique
    ON study_inclusion_criteria (study_uuid, criterion_uuid, type) WHERE deleted_at IS NULL;

CREATE TABLE study_exclusion_criteria (
    uuid           TEXT PRIMARY KEY NOT NULL,
    study_uuid     TEXT NOT NULL REFERENCES studies (uuid),
    criterion_uuid TEXT NOT NULL REFERENCES exclusion_criteria (uuid),
    type           TEXT NOT NULL CHECK (type IN ('duplicates', 'initial', 'final')),
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT,
    deleted_at     TEXT,
    server_rev     INTEGER
) STRICT;

CREATE UNIQUE INDEX study_exclusion_criteria_unique
    ON study_exclusion_criteria (study_uuid, criterion_uuid, type) WHERE deleted_at IS NULL;
