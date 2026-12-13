-- Fase 8: sincronização com a web (sync-api/README.md).

-- PDF pelo hash: é o que viaja; o caminho (`pdf_path`) continua só local. Os PDFs que já
-- existem recebem o hash ao abrir o projeto (o SQLite não calcula SHA-256).
ALTER TABLE studies ADD COLUMN pdf_sha256 TEXT;
ALTER TABLE studies ADD COLUMN pdf_size INTEGER;

-- Quem processa uma execução por IA: 'server' (fila da web), 'client:<uuid da instalação>'
-- ou NULL (execuções humanas). As execuções por IA já criadas recebem o desta instalação ao
-- abrir o projeto, enquanto ele não estiver vinculado a um servidor.
ALTER TABLE initial_screenings ADD COLUMN executor TEXT;
ALTER TABLE final_screenings ADD COLUMN executor TEXT;
ALTER TABLE extractions ADD COLUMN executor TEXT;
ALTER TABLE quality_assessments ADD COLUMN executor TEXT;

-- Valor de cada campo antes da alteração (fusão por campo no servidor, seção 5.1 do contrato).
ALTER TABLE sync_outbox ADD COLUMN base_fields TEXT CHECK (base_fields IS NULL OR json_valid(base_fields));
-- Último erro do servidor para esta alteração (`invalid`), mostrado na tela de sincronização.
ALTER TABLE sync_outbox ADD COLUMN last_error TEXT;

-- Preferências do vínculo e o lote enviado sem resposta (reenviado com o mesmo batchId).
ALTER TABLE sync_link ADD COLUMN mode TEXT NOT NULL DEFAULT 'manual'
    CHECK (mode IN ('manual', 'auto', 'paused'));
ALTER TABLE sync_link ADD COLUMN interval_minutes INTEGER NOT NULL DEFAULT 15;
ALTER TABLE sync_link ADD COLUMN sync_pdfs INTEGER NOT NULL DEFAULT 1 CHECK (sync_pdfs IN (0, 1));
ALTER TABLE sync_link ADD COLUMN omit_ai_io INTEGER NOT NULL DEFAULT 0 CHECK (omit_ai_io IN (0, 1));
ALTER TABLE sync_link ADD COLUMN pending_batch TEXT CHECK (pending_batch IS NULL OR json_valid(pending_batch));
ALTER TABLE sync_link ADD COLUMN role TEXT;

-- Tipo do conflito e a revisão do servidor vista nele ("manter o meu" envia com ela).
ALTER TABLE sync_conflicts ADD COLUMN kind TEXT NOT NULL DEFAULT 'fields'
    CHECK (kind IN ('fields', 'deletedRemotely', 'editedRemotely'));
ALTER TABLE sync_conflicts ADD COLUMN remote_rev INTEGER;

-- Uma linha por sincronização (tela de histórico).
CREATE TABLE sync_history (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    started_at  TEXT NOT NULL,
    finished_at TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('sync', 'clone', 'link')),
    pushed      INTEGER NOT NULL DEFAULT 0,
    pulled      INTEGER NOT NULL DEFAULT 0,
    conflicts   INTEGER NOT NULL DEFAULT 0,
    uploaded    INTEGER NOT NULL DEFAULT 0,
    downloaded  INTEGER NOT NULL DEFAULT 0,
    problems    TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(problems)),
    error       TEXT
) STRICT;
