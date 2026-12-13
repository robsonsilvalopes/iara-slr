# Contrato da sincronização desktop ↔ web (v1)

Este é o contrato que o desktop (`crates/alr-sync`) e a web (Laravel) seguem para sincronizar um
projeto. Ele detalha a seção 3.7 do `PLANO_IMPLEMENTACAO.md`. Os dois lados testam contra os
mesmos arquivos.

| Arquivo | O que é |
|---|---|
| `openapi.yaml` | Endpoints, cabeçalhos, códigos HTTP e autenticação (OpenAPI 3.1). |
| `schemas/common.json` | Tipos comuns: uuid, datas, status, executor, hash. |
| `schemas/change.json` | Envelope das alterações: `pushChange` (enviada) e `record` (recebida). |
| `schemas/api.json` | Corpos das requisições e respostas, e o erro (RFC 9457). |
| `schemas/entities/*.json` | Os campos de cada entidade (27). |
| `entities.json` | Lista das entidades na ordem de dependência, com a tabela no desktop e na web, quem altera e campos só locais. |
| `examples/` | Exemplos válidos e inválidos. `examples/index.json` diz o schema de cada um. |

Os schemas usam JSON Schema 2020-12 com `$id` em `https://sync-api.alr.invalid/v1/schemas/`.
Esse domínio não existe, o que é intencional (`.invalid` é reservado): os validadores precisam
carregar os arquivos locais, nunca buscar na rede.

**Testes:**
- No desktop, `cargo test -p alr-sync` confere os schemas, os exemplos, as referências do
  OpenAPI e o manifesto.
- Também no desktop, `cargo test -p alr-store sync_contract` confere que as tabelas têm
  exatamente as colunas do contrato.
- A web deve validar `examples/index.json` do mesmo jeito, por exemplo com `opis/json-schema`
  (Apache-2.0). Também deve validar as próprias respostas nos testes de feature.

## 1. Visão geral

```
desktop                                         servidor
  │ GET /meta ─────────────────────────────────▶ versão, limites, conta
  │ (só na 1ª vez) POST /projects ─────────────▶ cria o projeto com o uuid local
  │ (só na 1ª vez) POST /reviewers/claim ──────▶ liga revisores locais à conta
  │ POST /uploads … PUT … /complete ───────────▶ PDFs novos (por SHA-256)
  │ POST /changes  (push, em lotes) ───────────▶ resultado por alteração
  │ GET  /changes?since=cursor (pull, páginas) ◀ registros alterados + lápides
  │ GET  /files/{sha256} ──────────────────────▶ PDFs que faltam
```

- **Ordem de cada sincronização:** meta, uploads, push, pull, downloads. O push vem antes do pull
  para que o servidor faça a fusão por campo com os valores-base do cliente. Assim, o pull que
  vem depois só traz estado já resolvido.
- **Clonar** ("Baixar projeto do servidor") é um pull sem `since`, até `hasMore` ser `false`.
  Em seguida vêm os downloads dos PDFs.
- **Vincular** um projeto local tem três passos:
  1. `POST /projects`;
  2. `POST /reviewers/claim`;
  3. push de todos os registros como `insert`, na ordem de `entities.json`.

## 2. Identidade

- **Registros:** todo registro tem um `uuid` gerado onde nasce e que nunca muda. Os ids inteiros
  da web não aparecem no contrato.
- **Projeto:** o uuid do projeto é o uuid do registro `project` e também o da URL.
- **Revisores:** um revisor (`reviewer`) é uma pessoa dentro do projeto. O desktop cria o revisor
  local antes de conhecer a conta da web. Por isso existe `/reviewers/claim`: ele liga revisores
  à conta do token e preenche `user_uuid`. As permissões (seção 6) são checadas pela conta ligada
  ao revisor. O campo `user_uuid` só o servidor escreve.
- **Instalação:** cada instalação do desktop tem um uuid (`ALR-Client-Id`), gerado uma vez e
  guardado nas configurações. Ele aparece em `executor` e na lista de dispositivos da web.
- **Executor:** cada execução por IA tem um executor:
  - `server` quando roda na fila da web;
  - `client:<uuid da instalação>` quando roda num desktop;
  - `null` em execuções humanas.

  Só o executor grava os resultados por estudo, e a fila da web ignora execuções de um
  `client:`. Assim ninguém processa (nem paga) duas vezes.
- **Cliente OAuth:** o desktop faz login com o `client_id` fixo
  `0193a0f0-a1d0-7000-8000-00000000de5c` (cliente público, sem segredo). A web o cria com
  `php artisan sync:oauth-client`; uma instalação pode trocá-lo por `SYNC_OAUTH_CLIENT_ID`
  (decidido em 2026-12-12).
- **Revisor sem conta:** um registro cujo revisor (`reviewer_uuid` das execuções, `created_by`,
  `approved_by` e `consolidated_by` da calibração) não está ligado a uma conta da web recebe
  `invalid` com `missingReference`, até a pessoa entrar no projeto e o revisor ser ligado pela
  conta dela (`/reviewers/claim`). A web exige uma conta responsável em cada execução (decidido
  em 2026-12-12).

## 3. Campos

- **Nomes:** os nomes dos campos são as colunas do desktop, em snake_case. A web traduz pelo mapa
  da seção 9.
- **Envelope:** as colunas de sincronização (`uuid`, `created_at`, `updated_at`, `updated_by`,
  `deleted_at`, `server_rev`) não vão em `fields`. Elas viajam no envelope: `uuid`,
  `createdAt`, `updatedAt`, `updatedBy`, `deleted`/`deletedAt` e `rev`.
- **Colunas JSON:** viajam como valor JSON (objeto ou lista), nunca como texto com JSON dentro.
  São elas:
  - `calibration_settings`, `question_framework_elements`, `prisma_flow` e `prisma_checklist`;
  - `approval` e `consolidation`;
  - `evidence`.
- **`evidence`:** usa o **uuid** do campo de extração ou da questão de qualidade como chave. A web
  guarda com o id e traduz.
- **Decisões** (`*_status`, `status`): `0`, `1` ou `null`, nunca booleano. Já
  `quality_assessment`, `sample_calibration` e `search_date_limit` são booleanos.
- **Datas:** `date` é `AAAA-MM-DD`. Instantes são RFC 3339 em UTC com `Z`.
- **Só locais** (`localOnly` em `entities.json`), que não sincronizam:
  - `studies.pdf_path` e `md_path`;
  - o `number` das execuções, recalculado pela ordem de criação;
  - as tabelas `tasks`, `markdown_failures`, `sync_*` e `schema_info`.
- **PDF:** viaja pelo hash: `pdf_sha256` e `pdf_size` no estudo, e o arquivo por `/files` e
  `/uploads`.
- **Markdown:** não sincroniza na v1. Cada lado gera o seu a partir do PDF, e os conversores são
  diferentes.
- **Modelo das execuções:** vai como texto (`model_id` e `model_name`). A web resolve
  `ai_model_id` procurando em `available_models` do responsável e cria a entrada se não existir.
- **Templates:** só sincronizam os templates do projeto (`templates.project_id` preenchido).

## 4. Revisões, cursor e pull

- **Revisão do projeto:** o servidor mantém um contador por projeto. Toda alteração num registro,
  pela API ou pela própria web, incrementa o contador e grava o valor em `rev`. Por isso a web
  precisa de observers nos models.
- **O pull:** devolve o **estado atual** de cada registro com `rev` maior que o cursor, em ordem
  de `rev`. Não devolve o histórico.
  - Um registro alterado três vezes aparece uma vez.
  - Se ele mudar durante a paginação, aparece de novo numa página seguinte.
- **Lápides:** um registro apagado vem com `deleted: true`, `deletedAt` e sem `fields`. O
  servidor guarda as lápides por pelo menos 180 dias.
  - Um cursor mais velho que isso recebe `409 cursorExpired`.
  - O cliente então refaz o clone: ele mantém os registros com alteração pendente e descarta o
    resto.
- **Cursor:** é opaco (`r18452` é só um exemplo). O cliente guarda o último `cursor` em
  `sync_link.cursor`.
- **`omit=aiIo`:** deixa de fora `input_ai` e `output_ai`, que podem ser grandes. Os registros
  trazem `omitted`, e o cliente busca depois em `/records` se quiser.
- **Aplicar o pull no cliente:**
  - Um campo com alteração local ainda na outbox não é sobrescrito (isso só acontece com
    conflitos não resolvidos).
  - Os demais campos são gravados, junto com `server_rev = rev`, sem gerar outbox.
- **Apagar em cascata:** ao apagar um registro, o servidor gera as lápides dos dependentes. O
  cliente aplica as lápides que recebe e não deduz cascatas sozinho. A web hoje apaga em cascata
  pelo banco; com SoftDeletes, isso passa a ser feito no código.

## 5. Push

### 5.1 Compactação da outbox

Antes de enviar, o cliente reduz a outbox a **uma alteração por registro**:

| Pendências do registro | Vai como |
|---|---|
| insert + updates | `insert` com os valores finais |
| insert + … + delete | nada (o registro nunca existiu no servidor) |
| updates | `update` com os valores finais de cada campo alterado e, em `base`, o valor de cada campo **antes da primeira** alteração |
| updates + delete | `delete` com o `baseRev` da primeira alteração |

O cliente precisa do valor anterior de cada campo. Na Fase 8, a `sync_outbox` ganha uma coluna
`base_fields`, que `entity::update` preenche (ele já lê o valor atual antes de alterar).

### 5.2 Lotes

- **Ordem:** as alterações seguem a ordem de `entities.json` (pais antes dos filhos) e, dentro
  da mesma entidade, a ordem da outbox. Uma referência a um registro que não existe no servidor
  dá `invalid` com `missingReference`.
- **Limites:** até `limits.maxBatchChanges` alterações e `limits.maxBatchBytes` bytes por lote.
- **`batchId`:** é um uuid novo por lote, guardado até a resposta chegar. Se a rede cair, o mesmo
  lote é reenviado com o mesmo `batchId`, e o servidor devolve a resposta guardada.
- **PDFs:** o PDF de um estudo sobe antes do lote que traz `pdf_sha256`.

### 5.3 O que o servidor faz com cada alteração

Cada alteração roda na sua própria transação. A ordem das checagens é: permissão (seção 6),
schema, regras abaixo.

**insert**
- Uuid que já existe dá `invalid` com `alreadyExists`. Exceção: o `insert` do próprio projeto
  feito pelo dono, e o de um revisor ligado à conta da requisição, são os registros que o
  `POST /projects` já criou ao vincular. Nesses casos o servidor aplica os valores e responde
  `accepted` (decidido em 2026-12-12).
- O projeto não é criado nem apagado pelo push: `insert` e `delete` de `project` dão `invalid`
  com `schema`. Ele é criado com `POST /projects` e apagado na web.
- Os registros antigos da web sem `custom_id` recebem um na primeira sincronização do projeto.
- Chave única já ocupada por outro uuid (por exemplo, o mesmo critério no mesmo estudo e fase)
  dá `duplicate` com `existingUuid`.
- `custom_id` já usado por outro registro vivo: o servidor atribui o próximo livre e responde
  `accepted` com `normalized: {"custom_id": "S13"}`.
- Nos demais casos, `accepted` com `rev`.

**update**
- Registro inexistente dá `invalid` com `unknownRecord`.
- Registro apagado no servidor dá `conflict`, `kind: deletedRemotely`.
- Fusão campo a campo:
  - valor no servidor igual a `base[campo]`: aplica;
  - valor no servidor igual ao novo valor: nada a fazer;
  - nos demais casos: conflito no campo.
- Se nenhum campo conflitar, `accepted` com `rev`. Se algum conflitar, `conflict` com
  `kind: fields`, `fields` (os campos em conflito), `applied` (os campos aplicados mesmo assim),
  `rev` (se algo foi aplicado) e `server` (o registro atual).

**delete**
- Registro inexistente ou já apagado dá `accepted` (idempotente).
- `rev` atual diferente de `baseRev`, ou seja, alterado por outra pessoa depois da versão em que
  o cliente se baseou: `conflict` com `kind: editedRemotely` e `server`.
- Nos demais casos, apaga, gera as lápides em cascata e responde `accepted` com `rev`.

**Comparação de valores:** números comparam pelo valor (`2` e `2.0` são iguais); objetos e listas
JSON comparam pelo conteúdo.

### 5.4 O que o cliente faz com cada resultado

| Status | Cliente |
|---|---|
| `accepted` | Grava `server_rev = rev`, aplica `normalized` (sem gerar outbox) e tira da outbox. |
| `conflict` | Grava em `sync_conflicts` um registro por campo em `fields` (ou um para o registro, em `deletedRemotely`/`editedRemotely`), com o valor local e o do servidor. Aplica `server` nos demais campos. Os campos em conflito ficam fora dos próximos envios até a pessoa resolver. |
| `duplicate` | Troca o uuid local por `existingUuid` (nas referências também) e tira da outbox. |
| `forbidden` | Desfaz a alteração local com o valor do servidor (o próximo pull traz) e avisa. Não reenvia. |
| `invalid` | Mantém na outbox, marca o erro e avisa (bug ou referência faltando; aparece no histórico). |

### 5.5 Resolver um conflito (seção 3.7.4 do plano)

- **"Manter o meu":** o cliente envia um `update` com `base` igual ao valor do servidor visto no
  conflito e `baseRev` igual ao `rev` dele.
- **"Usar o do servidor":** grava o valor do servidor e descarta a pendência.
- **"Restaurar"** (registro apagado no servidor e editado aqui): o cliente envia um `insert` com
  um **uuid novo** e os valores locais. Lápides não ressuscitam.

## 6. Quem pode alterar o quê

O servidor checa cada alteração. O desktop só usa estas regras para habilitar ou desabilitar as
telas. A coluna `writer` de `entities.json` diz a regra de cada entidade:

| `writer` | Entidades | Quem altera |
|---|---|---|
| `owner` | `project`, perguntas, critérios, strings, templates, questões e opções de qualidade, campos de extração, `study`, critérios do estudo (`study_*_criterion`), calibração, e as execuções em si (`initial_screening`, `final_screening`, `extraction`, `quality_assessment`) | O dono do projeto. |
| `run` | Os resultados por estudo de uma execução: `*_screening_study`, `screening_*_criterion`, `extraction_study`, `extraction_value`, `quality_assessment_study`, `quality_score` | Numa execução humana, a conta ligada ao `reviewer_uuid` da execução. Numa execução por IA, só o executor: `client:<id>` igual ao `ALR-Client-Id` da requisição, e a conta precisa ser a do responsável (nem o dono grava por ele). Com `server`, nenhum cliente. |
| `self` | `reviewer` | Qualquer membro insere um revisor. Só a conta ligada a ele altera nome e iniciais. Um revisor ainda sem conta é alterado pelo dono. |

- **Colaboradores:** veem tudo e só escrevem nos resultados das execuções de que são
  responsáveis. Por isso a dupla avaliação não gera conflito: cada revisor escreve só nos
  próprios registros.
- **O executor:** só o dono muda o executor de uma execução, por exemplo para passar a
  processar na web uma execução criada no desktop.
- **Criar execuções:** só o dono cria triagens, extrações e avaliações, inclusive as humanas
  de um colaborador (decidido em 2026-12-10).
- **Chaves de API:** cada pessoa usa a própria chave, sempre. Uma execução por IA roda com a
  chave do **responsável** (`reviewer_uuid`): no desktop, só a instalação do responsável pode
  ser o executor; na web (`server`), a fila usa a chave da conta do responsável. O dono nunca
  usa a chave de um colaborador, e o colaborador nunca usa a do dono. Se o responsável não tem
  chave, a execução fica parada até ele cadastrar uma (decidido em 2026-12-10).
- **Executor no desktop:** o dono só grava `executor: client:<id>` se `<id>` for uma instalação
  já usada pela conta do responsável. Senão, `forbidden` com `executorMismatch`.
- **Contas com vários revisores:** se uma conta está ligada a mais de um revisor do projeto, o
  servidor usa o primeiro como autor quando a alteração não diz qual é.
- **Códigos:** recusas vêm como `forbidden`, com `notOwner`, `notRunWriter`, `notReviewerOwner`
  ou `executorMismatch`.

## 7. Arquivos

- **Identidade:** cada arquivo é identificado pelo SHA-256 (hex minúsculo) dentro do projeto. O
  mesmo PDF em dois estudos é guardado uma vez.
- **Upload em partes e retomável:**
  1. `POST /uploads` devolve `uploadId`, `received` e `chunkBytes`;
  2. `PUT` das partes, sempre a partir de `received`;
  3. `POST …/complete`, quando o servidor confere o hash.

  Um upload aberto expira em `expiresAt`. Uma parte fora de ordem recebe `409 uploadOffset`, com
  `received` no corpo do erro.
- **Download:** `GET /files/{sha256}` com `Range` para retomar. O cliente confere o hash antes
  de gravar em `pdfs/`.
- **Limites:** só `application/pdf` na v1, até `limits.maxFileBytes`. O desktop já recusa PDFs
  acima de 50 MB.
- **PDF fora da sincronização:** se a pessoa desligou os PDFs ou o arquivo passa do limite, o
  estudo sobe com `pdf_sha256` mesmo assim. O outro lado mostra que o PDF existe mas não foi
  baixado.
- **`missingFile`:** o servidor só responde `invalid` com `missingFile` quando existe um upload
  daquele hash ainda aberto. O cliente termina o upload e reenvia. Um hash que nunca foi enviado
  é aceito e o estudo fica sem arquivo na web (decidido em 2026-12-12).
- **Na web:** o arquivo fica guardado uma vez por projeto, e cada estudo recebe uma cópia
  própria, porque a web apaga o PDF do estudo ao trocá-lo ou ao apagar o estudo. O hash dos PDFs
  enviados pela web é calculado na primeira vez que são servidos, o que pode deixar lenta a
  primeira sincronização de um projeto grande.

## 8. Versões

- **Caminho:** `/api/sync/v1`. Mudanças que quebram compatibilidade (mudar o sentido de um campo,
  tirar um endpoint) vão para `/v2`.
- **`schemaVersion`:** fica em `entities.json` (hoje `1`) e o cliente a envia em
  `ALR-Schema-Version`. Ela sobe a cada mudança nas entidades (campo novo, entidade nova).
- **Servir a versão do cliente:** o servidor responde no formato da versão que o cliente
  declarou, sem campos de versões mais novas. Isso é necessário porque os schemas não aceitam
  campos desconhecidos (`additionalProperties: false`). Ao receber de um cliente antigo, o
  servidor preenche os campos novos com o padrão.
- **Versão fora da lista:** uma versão fora de `schemaVersions` (de `/meta`) recebe
  `409 incompatibleVersion`, e o desktop pede para atualizar o app.

## 9. Mapa para a web

`entities.json` traz a tabela da web de cada entidade. Os campos com nome diferente:

| Entidade | Web → contrato |
|---|---|
| `project` | `objetivo` → `objective` |
| `study` | `status_duplicados_exclusao` → `duplicates_status`; `status_selecao_inicial` → `initial_status`; `origem_selecao_inicial` → `initial_origin`; `comentario_selecao_inicial` → `initial_comment`; `status_selecao_final` → `final_status`; `comentario_selecao_final` → `final_comment`; `status_extracao` → `extraction_status`; `search_string_id` → `search_string_uuid`; `pdf_path` → `pdf_sha256`/`pdf_size` (hash do arquivo) |
| `initial_screening`, `final_screening` | `nome` → `name`; `tipo` → `kind`; `data` → `date`; `responsavel_id` → `reviewer_uuid`; `ai_model_id` → `model_id`/`model_name`; `template_id` → `template_uuid`; `initial_calibration_id` → `calibration_uuid` |
| `extraction`, `quality_assessment` | `responsavel_id`/`responsible_id` → `reviewer_uuid`; `type` → `kind`; `ai_model_id` → `model_id`/`model_name` |
| `*_screening_study`, `extraction_study`, `quality_assessment_study` | `total_duration` → `duration_ms`; `evidence` com uuid no lugar do id |
| `screening_*_criterion` | `study_*_criteria_screening`: `initial_screening_id`/`final_screening_id` → `phase` + `screening_uuid` |
| `extraction_field` | tabela `extraction_data` |
| `extraction_value` | tabela `study_extraction_data`; `extraction_data_id` → `field_uuid` |
| `quality_score` | tabela `study_quality_scores` |

Valores que mudam:
- **Tipo da execução:** `Human` → `human`, `AI OpenRouter` → `openRouter`, `AI Local` →
  `ollama`.
- **Referências a usuário:** colunas como `responsavel_id`, `created_by` e `approved_by` viram o
  uuid do revisor ligado ao usuário no projeto.

## 10. O que falta em cada lado

**Desktop (Fase 8):** implementado (2026-12-13).
- Migration `0009`: `studies.pdf_sha256`/`pdf_size` (calculados ao abrir para os PDFs que já
  existem), `executor` nas quatro tabelas de execução, `sync_outbox.base_fields` e
  `last_error`, preferências do vínculo em `sync_link`, `sync_conflicts.kind`/`remote_rev` e a
  tabela `sync_history`. `notYetInDesktop` saiu de `entities.json`.
- `ALR-Client-Id` gerado uma vez nas configurações (`installation_id`).
- Execução por IA: só processa se o executor for vazio ou desta instalação; senão o erro
  `notExecutor` diz que ela pertence a outro lugar.
- `alr-sync`: OAuth com PKCE e loopback, cliente HTTP com renovação do token, compactação da
  outbox, push em lotes reenviáveis, pull, uploads em partes e downloads retomáveis, clonar e
  vincular. Testado contra um servidor simulado (`crates/alr-sync/tests/engine.rs`).
- Telas: Configurações → Servidor web, Projeto → Sincronização (conflitos, histórico,
  preferências), indicador na barra do projeto e "Baixar do servidor" na tela inicial.
- Outbox antiga: o push manda os valores atuais da linha, então `evidence` gravado como texto
  sai como objeto.
- **Lacuna:** a API não tem endpoint de revogação. Desconectar apaga só o token local; a
  revogação no servidor é feita na web (Configurações → Dispositivos).

**Web (seção 3.7.6 do plano, mais o que este contrato pede):**
- **Tabelas sincronizadas:** precisam de `uuid`, SoftDeletes e `rev`. O projeto precisa do
  contador de revisão. Os observers incrementam a revisão em toda alteração e geram as lápides
  em cascata.
- **Revisores:** uma tabela de revisores por projeto, ligando uuid a `user_id`. A web hoje usa
  `users` direto.
- **Respostas por versão:** serializar por `schemaVersion`.
- **Lotes:** guardar as respostas por `batchId`.
- **Uploads:** em partes, com armazenamento por hash.
- **Executor:** coluna `executor` nas execuções; os jobs da fila pulam as execuções de um
  `client:`.
- **OAuth:** Passport com PKCE, escopo `sync`, redirecionamento para `127.0.0.1` em qualquer
  porta e lista de dispositivos.

## 11. Decisões e pendências

Decidido (2026-12-10):
- Só o dono cria execuções (seção 6).
- Cada pessoa usa a própria chave de API; a execução roda com a chave do responsável (seção 6).
- Os templates da web sem `project_id` (globais) não sincronizam.

Decidido (2026-12-12):
- O `client_id` OAuth do desktop é fixo (seção 2).
- Um revisor sem conta na web não pode ser o responsável nem o autor gravado de um registro
  enviado: `invalid` com `missingReference` até ser ligado (seção 2).
- O `insert` do projeto e dos revisores que o `POST /projects` já criou é aceito e aplica os
  valores, em vez de `alreadyExists` (seção 5.3).
- `missingFile` só enquanto há um upload daquele hash aberto; um hash nunca enviado é aceito sem
  arquivo (seção 7).
- O dono altera os revisores ainda sem conta (seção 6).
- O projeto não é criado nem apagado pelo push: `invalid` com `schema` (seção 5.3).
- Um executor `client:<id>` precisa ser uma instalação da conta do responsável; senão,
  `executorMismatch` (seção 6).
- Os registros antigos sem `custom_id` recebem um na primeira sincronização (seção 5.3).
- Os templates da web sem `type` não sincronizam.
- Uma conta ligada a vários revisores aparece como o primeiro deles (seção 6).

Em aberto:
- **Markdown:** fora da v1. Reavaliar se a diferença entre os conversores atrapalhar a comparação
  de execuções feitas em lados diferentes.
