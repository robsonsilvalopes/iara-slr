-- PDF → Markdown (Fase 2c).
-- O Markdown é gerado em cada computador a partir do PDF (studies.md_path aponta para
-- markdown/<nome do PDF>.md). Quando a conversão falha, o motivo fica aqui, ligado ao PDF que
-- falhou, para não tentar de novo a cada abertura. Tabela só local: não sincroniza.
CREATE TABLE markdown_failures (
    study_uuid TEXT PRIMARY KEY NOT NULL REFERENCES studies (uuid),
    pdf_path   TEXT NOT NULL,
    reason     TEXT NOT NULL CHECK (reason IN ('noText', 'encrypted', 'unreadable', 'missing')),
    detail     TEXT,
    failed_at  TEXT NOT NULL
) STRICT;
