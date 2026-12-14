-- Esquema inicial de um projeto (.alrproj/project.db).
--
-- Toda tabela de domínio carrega os campos de sincronização (seção 3.3 do plano):
--   uuid        chave entre sistemas (UUIDv7, gerado onde o registro nasce)
--   created_at  / updated_at  RFC 3339 em UTC
--   updated_by  uuid do revisor que fez a última alteração
--   deleted_at  lápide: registros não são apagados, são marcados
--   server_rev  versão do servidor web; NULL enquanto nunca sincronizado
-- Cada alteração local também é gravada em sync_outbox pela camada de repositório.

CREATE TABLE schema_info (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;

-- Revisores que já registraram algo no projeto. O revisor local é inserido ao abrir o
-- projeto; revisores de triagens importadas (ou, depois, da web) também entram aqui.
CREATE TABLE reviewers (
    uuid           TEXT PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL,
    initials       TEXT,
    remote_user_id TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT,
    deleted_at     TEXT,
    server_rev     INTEGER
) STRICT;

-- Uma linha só: o projeto desta pasta. Colunas equivalentes às de `projects` da web.
CREATE TABLE project (
    id                          INTEGER PRIMARY KEY CHECK (id = 1),
    uuid                        TEXT NOT NULL UNIQUE,
    name                        TEXT NOT NULL,
    description                 TEXT,
    objective                   TEXT,
    research_time_interval      TEXT,
    area                        TEXT,
    type_of_publication         TEXT,
    quality_assessment          INTEGER NOT NULL DEFAULT 0 CHECK (quality_assessment IN (0, 1)),
    sample_calibration          INTEGER NOT NULL DEFAULT 0 CHECK (sample_calibration IN (0, 1)),
    calibration_settings        TEXT CHECK (calibration_settings IS NULL OR json_valid(calibration_settings)),
    question_framework          TEXT,
    question_framework_elements TEXT CHECK (question_framework_elements IS NULL OR json_valid(question_framework_elements)),
    search_date_limit           INTEGER NOT NULL DEFAULT 0 CHECK (search_date_limit IN (0, 1)),
    search_date_from            TEXT,
    search_date_to              TEXT,
    prisma_flow                 TEXT CHECK (prisma_flow IS NULL OR json_valid(prisma_flow)),
    prisma_checklist            TEXT CHECK (prisma_checklist IS NULL OR json_valid(prisma_checklist)),
    created_at                  TEXT NOT NULL,
    updated_at                  TEXT NOT NULL,
    updated_by                  TEXT REFERENCES reviewers (uuid),
    deleted_at                  TEXT,
    server_rev                  INTEGER
) STRICT;

-- Alterações locais ainda não enviadas a um servidor. Sem vínculo com servidor, só acumula;
-- a Fase 8 envia, compacta e limpa. changed_fields guarda os novos valores dos campos
-- alterados (fusão por campo, seção 3.7.4); base_rev é o server_rev em que a alteração se baseou.
CREATE TABLE sync_outbox (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    entity         TEXT NOT NULL,
    entity_uuid    TEXT NOT NULL,
    op             TEXT NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
    changed_fields TEXT NOT NULL CHECK (json_valid(changed_fields)),
    base_rev       INTEGER,
    reviewer_uuid  TEXT,
    created_at     TEXT NOT NULL
) STRICT;

CREATE INDEX sync_outbox_entity ON sync_outbox (entity, entity_uuid);

-- Vínculo com um projeto do servidor web (Fase 8). Vazio na v1.
CREATE TABLE sync_link (
    id                  INTEGER PRIMARY KEY CHECK (id = 1),
    server_url          TEXT NOT NULL,
    remote_project_uuid TEXT NOT NULL,
    cursor              TEXT,
    linked_at           TEXT NOT NULL,
    last_sync_at        TEXT
) STRICT;

-- Conflitos de sincronização à espera de decisão (Fase 8). Vazio na v1.
CREATE TABLE sync_conflicts (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    entity            TEXT NOT NULL,
    entity_uuid       TEXT NOT NULL,
    field             TEXT,
    local_value       TEXT,
    remote_value      TEXT,
    remote_updated_by TEXT,
    remote_updated_at TEXT,
    detected_at       TEXT NOT NULL,
    resolved_at       TEXT,
    resolution        TEXT CHECK (resolution IS NULL OR resolution IN ('local', 'remote', 'restored'))
) STRICT;
