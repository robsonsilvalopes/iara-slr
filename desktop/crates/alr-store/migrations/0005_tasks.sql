-- Fila de tarefas em segundo plano (Fase 3, seção 3.4 do plano): substitui a fila `jobs` do
-- Laravel. Uma tarefa por estudo, agrupada pela triagem/extração que a criou (group_uuid).
-- Ao abrir o projeto, as que estavam 'running' voltam para 'pending' e são retomadas.
-- Tabela só local: não sincroniza (o resultado de cada tarefa vai para as tabelas da fase).
CREATE TABLE tasks (
    id          INTEGER PRIMARY KEY,
    group_uuid  TEXT NOT NULL,
    kind        TEXT NOT NULL,
    -- Quem executa: define o limite de tarefas simultâneas (openRouter, ollama...).
    provider    TEXT NOT NULL,
    -- Em geral o uuid do estudo; uma tarefa por alvo em cada grupo.
    target      TEXT,
    payload     TEXT NOT NULL DEFAULT '{}',
    state       TEXT NOT NULL DEFAULT 'pending'
                CHECK (state IN ('pending', 'running', 'done', 'failed', 'cancelled')),
    attempts    INTEGER NOT NULL DEFAULT 0,
    -- Nova tentativa não antes deste instante (ms desde 1970, UTC): limite de pedidos e falhas
    -- temporárias da API.
    not_before  INTEGER,
    error       TEXT,
    result      TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    UNIQUE (group_uuid, target)
) STRICT;

CREATE INDEX tasks_queue ON tasks (provider, state, id);
CREATE INDEX tasks_group ON tasks (group_uuid, state);
