-- Planejamento (Fase 1): perguntas de pesquisa, critérios, strings de busca, templates de prompt
-- e questões de avaliação de qualidade (as telas da qualidade chegam na Fase 6; as tabelas já
-- existem para o JSON de planejamento ir e voltar completo).
-- Os nomes das colunas de texto são os da web, que também são os campos do JSON de exportação.
-- A ordem de inserção (rowid) é a ordem de exibição e de exportação, como o id na web.

CREATE TABLE research_questions (
    uuid              TEXT PRIMARY KEY NOT NULL,
    custom_id         TEXT NOT NULL,
    research_question TEXT NOT NULL,
    answer            TEXT,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    updated_by        TEXT,
    deleted_at        TEXT,
    server_rev        INTEGER
) STRICT;

CREATE TABLE inclusion_criteria (
    uuid               TEXT PRIMARY KEY NOT NULL,
    custom_id          TEXT NOT NULL,
    inclusion_criteria TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    updated_by         TEXT,
    deleted_at         TEXT,
    server_rev         INTEGER
) STRICT;

CREATE TABLE exclusion_criteria (
    uuid               TEXT PRIMARY KEY NOT NULL,
    custom_id          TEXT NOT NULL,
    exclusion_criteria TEXT NOT NULL,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    updated_by         TEXT,
    deleted_at         TEXT,
    server_rev         INTEGER
) STRICT;

CREATE TABLE search_strings (
    uuid       TEXT PRIMARY KEY NOT NULL,
    database   TEXT NOT NULL,
    api_source TEXT CHECK (api_source IS NULL OR api_source IN ('ieee', 'scopus', 'openalex', 'pubmed')),
    string     TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT,
    deleted_at TEXT,
    server_rev INTEGER
) STRICT;

CREATE TABLE templates (
    uuid       TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    type       TEXT NOT NULL CHECK (type IN ('initial', 'final', 'extraction', 'quality')),
    template   TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT,
    deleted_at TEXT,
    server_rev INTEGER
) STRICT;

CREATE TABLE quality_questions (
    uuid       TEXT PRIMARY KEY NOT NULL,
    custom_id  TEXT NOT NULL,
    dimension  TEXT,
    question   TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT,
    deleted_at TEXT,
    server_rev INTEGER
) STRICT;

CREATE TABLE quality_question_options (
    uuid          TEXT PRIMARY KEY NOT NULL,
    question_uuid TEXT NOT NULL REFERENCES quality_questions (uuid),
    score         REAL NOT NULL,
    description   TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    updated_by    TEXT,
    deleted_at    TEXT,
    server_rev    INTEGER
) STRICT;

CREATE INDEX quality_question_options_question ON quality_question_options (question_uuid);
