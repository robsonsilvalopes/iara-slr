# Desktop ↔ web sync contract (v1)

This is the contract that the desktop app (`crates/alr-sync`) and the web app (Laravel) follow to
sync a project. It details section 3.7 of `IMPLEMENTATION_PLAN.md`. Both sides are tested against
the same files.

| File | What it is |
|---|---|
| `openapi.yaml` | Endpoints, headers, HTTP status codes and authentication (OpenAPI 3.1). |
| `schemas/common.json` | Common types: uuid, dates, status, executor, hash. |
| `schemas/change.json` | Envelope of the changes: `pushChange` (sent) and `record` (received). |
| `schemas/api.json` | Request and response bodies, and the error (RFC 9457). |
| `schemas/entities/*.json` | The fields of each entity (27). |
| `entities.json` | List of the entities in dependency order, with the desktop and web tables, who writes them and the local-only fields. |
| `examples/` | Valid and invalid examples. `examples/index.json` gives the schema of each one. |

The schemas use JSON Schema 2020-12 with `$id` under `https://sync-api.alr.invalid/v1/schemas/`.
That domain does not exist, on purpose (`.invalid` is reserved): validators must load the local
files and never fetch them from the network.

**Tests:**
- In the desktop app, `cargo test -p alr-sync` checks the schemas, the examples, the OpenAPI
  references and the manifest.
- Also in the desktop app, `cargo test -p alr-store sync_contract` checks that the tables have
  exactly the columns of the contract.
- The web app must validate `examples/index.json` in the same way, for example with
  `opis/json-schema` (Apache-2.0). It must also validate its own responses in the feature tests.

## 1. Overview

```
desktop                                         server
  │ GET /meta ─────────────────────────────────▶ version, limits, account
  │ (first time only) POST /projects ──────────▶ creates the project with the local uuid
  │ (first time only) POST /reviewers/claim ───▶ links local reviewers to the account
  │ POST /uploads … PUT … /complete ───────────▶ new PDFs (by SHA-256)
  │ POST /changes  (push, in batches) ─────────▶ one result per change
  │ GET  /changes?since=cursor (pull, pages) ◀── changed records + tombstones
  │ GET  /files/{sha256} ──────────────────────▶ missing PDFs
```

- **Order of each sync:** meta, uploads, push, pull, downloads. The push comes before the pull so
  that the server merges field by field using the client's base values. The pull that follows then
  only brings state that is already resolved.
- **Cloning** ("Download project from the server") is a pull without `since`, until `hasMore` is
  `false`. The PDF downloads come next.
- **Linking** a local project takes three steps:
  1. `POST /projects`;
  2. `POST /reviewers/claim`;
  3. push of every record as an `insert`, in the order of `entities.json`.

## 2. Identity

- **Records:** every record has a `uuid` generated where it is created, which never changes. The
  integer ids of the web app do not appear in the contract.
- **Project:** the uuid of the project is the uuid of the `project` record and also the one in the
  URL.
- **Reviewers:** a `reviewer` is a person within the project. The desktop app creates the local
  reviewer before it knows the web account. That is why `/reviewers/claim` exists: it links
  reviewers to the account of the token and fills in `user_uuid`. Permissions (section 6) are
  checked against the account linked to the reviewer. Only the server writes `user_uuid`.
- **Installation:** each desktop installation has a uuid (`ALR-Client-Id`), generated once and
  kept in the settings. It appears in `executor` and in the web app's list of devices.
- **Executor:** every AI run has an executor:
  - `server` when it runs in the web queue;
  - `client:<installation uuid>` when it runs on a desktop;
  - `null` for human runs.

  Only the executor writes the per-study results, and the web queue ignores the runs of a
  `client:`. This way nobody processes (or pays for) the same work twice.
- **OAuth client:** the desktop app signs in with the fixed `client_id`
  `0193a0f0-a1d0-7000-8000-00000000de5c` (public client, no secret). The web app creates it with
  `php artisan sync:oauth-client`; an installation can replace it through `SYNC_OAUTH_CLIENT_ID`
  (decided on 2026-12-12).
- **Reviewer without an account:** a record whose reviewer (`reviewer_uuid` of the runs;
  `created_by`, `approved_by` and `consolidated_by` of the calibration) is not linked to a web
  account gets `invalid` with `missingReference`, until the person joins the project and the
  reviewer is linked by that person's account (`/reviewers/claim`). The web app requires a
  responsible account for every run (decided on 2026-12-12).

## 3. Fields

- **Names:** field names are the desktop columns, in snake_case. The web app translates them with
  the map in section 9.
- **Envelope:** the sync columns (`uuid`, `created_at`, `updated_at`, `updated_by`, `deleted_at`,
  `server_rev`) do not go in `fields`. They travel in the envelope: `uuid`, `createdAt`,
  `updatedAt`, `updatedBy`, `deleted`/`deletedAt` and `rev`.
- **JSON columns:** they travel as a JSON value (object or list), never as text containing JSON.
  They are:
  - `calibration_settings`, `question_framework_elements`, `prisma_flow` and `prisma_checklist`;
  - `approval` and `consolidation`;
  - `evidence`.
- **`evidence`:** its keys are the **uuid** of the extraction field or of the quality question.
  The web app stores it with the id and translates.
- **Decisions** (`*_status`, `status`): `0`, `1` or `null`, never a boolean. On the other hand,
  `quality_assessment`, `sample_calibration` and `search_date_limit` are booleans.
- **Dates:** `date` is `YYYY-MM-DD`. Instants are RFC 3339 in UTC with `Z`.
- **Local only** (`localOnly` in `entities.json`), not synced:
  - `studies.pdf_path` and `md_path`;
  - the `number` of the runs, recalculated from the creation order;
  - the tables `tasks`, `markdown_failures`, `sync_*` and `schema_info`.
- **PDF:** it travels by hash: `pdf_sha256` and `pdf_size` in the study, and the file through
  `/files` and `/uploads`.
- **Markdown:** not synced in v1. Each side generates its own from the PDF, and the converters are
  different.
- **Model of the runs:** sent as text (`model_id` and `model_name`). The web app resolves
  `ai_model_id` by searching the `available_models` of the responsible person and creates the
  entry if there is none.
- **Templates:** only the templates of the project are synced (those with `templates.project_id`
  filled in).

## 4. Revisions, cursor and pull

- **Project revision:** the server keeps one counter per project. Every change to a record,
  through the API or in the web app itself, increments the counter and stores the value in `rev`.
  That is why the web app needs observers on its models.
- **The pull:** returns the **current state** of each record whose `rev` is greater than the
  cursor, ordered by `rev`. It does not return the history.
  - A record changed three times appears once.
  - If it changes during pagination, it appears again on a later page.
- **Tombstones:** a deleted record comes with `deleted: true`, `deletedAt` and no `fields`. The
  server keeps tombstones for at least 180 days.
  - A cursor older than that gets `409 cursorExpired`.
  - The client then clones again: it keeps the records that have pending changes and discards the
    rest.
- **Cursor:** it is opaque (`r18452` is only an example). The client keeps the last `cursor` in
  `sync_link.cursor`.
- **`omit=aiIo`:** leaves out `input_ai` and `output_ai`, which can be large. The records carry
  `omitted`, and the client can fetch them later from `/records` if it wants to.
- **Applying the pull on the client:**
  - A field with a local change still in the outbox is not overwritten (this only happens with
    unresolved conflicts).
  - The other fields are written, together with `server_rev = rev`, without adding to the outbox.
- **Cascading deletes:** when a record is deleted, the server generates the tombstones of its
  dependents. The client applies the tombstones it receives and does not work out cascades by
  itself. The web app currently cascades in the database; with SoftDeletes, this moves to the
  code.

## 5. Push

### 5.1 Compacting the outbox

Before sending, the client reduces the outbox to **one change per record**:

| Pending changes of the record | Sent as |
|---|---|
| insert + updates | `insert` with the final values |
| insert + … + delete | nothing (the record never existed on the server) |
| updates | `update` with the final value of each changed field and, in `base`, the value of each field **before the first** change |
| updates + delete | `delete` with the `baseRev` of the first change |

The client needs the previous value of each field. In Phase 8, `sync_outbox` gets a
`base_fields` column, filled in by `entity::update` (which already reads the current value before
changing it).

### 5.2 Batches

- **Order:** changes follow the order of `entities.json` (parents before children) and, within the
  same entity, the order of the outbox. A reference to a record that does not exist on the server
  gives `invalid` with `missingReference`.
- **Limits:** up to `limits.maxBatchChanges` changes and `limits.maxBatchBytes` bytes per batch.
- **`batchId`:** a new uuid per batch, kept until the response arrives. If the network drops, the
  same batch is sent again with the same `batchId`, and the server returns the stored response.
- **PDFs:** the PDF of a study is uploaded before the batch that carries `pdf_sha256`.

### 5.3 What the server does with each change

Each change runs in its own transaction. The checks happen in this order: permission (section 6),
schema, then the rules below.

**insert**
- A uuid that already exists gives `invalid` with `alreadyExists`. Exception: the `insert` of the
  project itself made by the owner, and that of a reviewer linked to the account of the request,
  are the records that `POST /projects` already created when linking. In those cases the server
  applies the values and answers `accepted` (decided on 2026-12-12).
- The project is neither created nor deleted by the push: `insert` and `delete` of `project` give
  `invalid` with `schema`. It is created with `POST /projects` and deleted in the web app.
- Old web records without a `custom_id` get one on the first sync of the project.
- A unique key already taken by another uuid (for example, the same criterion on the same study
  and phase) gives `duplicate` with `existingUuid`.
- A `custom_id` already used by another live record: the server assigns the next free one and
  answers `accepted` with `normalized: {"custom_id": "S13"}`.
- In every other case, `accepted` with `rev`.

**update**
- A record that does not exist gives `invalid` with `unknownRecord`.
- A record deleted on the server gives `conflict`, `kind: deletedRemotely`.
- Field-by-field merge:
  - server value equal to `base[field]`: apply;
  - server value equal to the new value: nothing to do;
  - otherwise: conflict on that field.
- If no field conflicts, `accepted` with `rev`. If any field conflicts, `conflict` with
  `kind: fields`, `fields` (the conflicting fields), `applied` (the fields applied anyway), `rev`
  (if anything was applied) and `server` (the current record).

**delete**
- A record that does not exist or is already deleted gives `accepted` (idempotent).
- A current `rev` different from `baseRev`, meaning that someone else changed the record after the
  version the client was based on: `conflict` with `kind: editedRemotely` and `server`.
- In every other case, it deletes the record, generates the cascading tombstones and answers
  `accepted` with `rev`.

**Comparing values:** numbers are compared by value (`2` and `2.0` are equal); JSON objects and
lists are compared by content.

### 5.4 What the client does with each result

| Status | Client |
|---|---|
| `accepted` | Stores `server_rev = rev`, applies `normalized` (without adding to the outbox) and removes the change from the outbox. |
| `conflict` | Stores in `sync_conflicts` one entry per field in `fields` (or one for the whole record, for `deletedRemotely`/`editedRemotely`), with the local value and the server value. Applies `server` to the other fields. The conflicting fields stay out of the next pushes until the person resolves them. |
| `duplicate` | Replaces the local uuid with `existingUuid` (in the references too) and removes the change from the outbox. |
| `forbidden` | Reverts the local change to the server value (the next pull brings it) and tells the person. Does not send it again. |
| `invalid` | Keeps the change in the outbox, marks the error and tells the person (a bug or a missing reference; it appears in the history). |

### 5.5 Resolving a conflict (section 3.7.4 of the plan)

- **"Keep mine":** the client sends an `update` with `base` equal to the server value seen in the
  conflict and `baseRev` equal to its `rev`.
- **"Use the server's":** stores the server value and discards the pending change.
- **"Restore"** (record deleted on the server and edited here): the client sends an `insert` with
  a **new uuid** and the local values. Tombstones do not come back to life.

## 6. Who can change what

The server checks every change. The desktop app only uses these rules to enable or disable
screens. The `writer` column of `entities.json` gives the rule of each entity:

| `writer` | Entities | Who can change them |
|---|---|---|
| `owner` | `project`, research questions, criteria, search strings, templates, quality questions and options, extraction fields, `study`, study criteria (`study_*_criterion`), calibration, and the runs themselves (`initial_screening`, `final_screening`, `extraction`, `quality_assessment`) | The project owner. |
| `run` | The per-study results of a run: `*_screening_study`, `screening_*_criterion`, `extraction_study`, `extraction_value`, `quality_assessment_study`, `quality_score` | In a human run, the account linked to the `reviewer_uuid` of the run. In an AI run, only the executor: `client:<id>` equal to the `ALR-Client-Id` of the request, and the account must be that of the responsible person (not even the owner writes on their behalf). With `server`, no client. |
| `self` | `reviewer` | Any member can insert a reviewer. Only the account linked to the reviewer changes the name and initials. A reviewer that has no account yet is changed by the owner. |

- **Collaborators:** they see everything and only write the results of the runs they are
  responsible for. That is why double review does not cause conflicts: each reviewer writes only
  to their own records.
- **The executor:** only the owner changes the executor of a run, for example to have the web app
  process a run created on the desktop.
- **Creating runs:** only the owner creates screenings, extractions and assessments, including the
  human ones of a collaborator (decided on 2026-12-10).
- **API keys:** each person always uses their own key. An AI run uses the key of the **responsible
  person** (`reviewer_uuid`): on the desktop, only an installation of the responsible person can
  be the executor; on the web (`server`), the queue uses the key of the responsible person's
  account. The owner never uses a collaborator's key, and a collaborator never uses the owner's.
  If the responsible person has no key, the run waits until they add one (decided on 2026-12-10).
- **Executor on the desktop:** the owner can only store `executor: client:<id>` if `<id>` is an
  installation already used by the responsible person's account. Otherwise, `forbidden` with
  `executorMismatch`.
- **Accounts with several reviewers:** if an account is linked to more than one reviewer of the
  project, the server uses the first one as the author when the change does not say which.
- **Codes:** refusals come as `forbidden`, with `notOwner`, `notRunWriter`, `notReviewerOwner` or
  `executorMismatch`.

## 7. Files

- **Identity:** each file is identified by its SHA-256 (lowercase hex) within the project. The
  same PDF in two studies is stored once.
- **Chunked, resumable upload:**
  1. `POST /uploads` returns `uploadId`, `received` and `chunkBytes`;
  2. `PUT` of the chunks, always starting from `received`;
  3. `POST …/complete`, when the server checks the hash.

  An open upload expires at `expiresAt`. A chunk out of order gets `409 uploadOffset`, with
  `received` in the body of the error.
- **Download:** `GET /files/{sha256}` with `Range` to resume. The client checks the hash before
  writing to `pdfs/`.
- **Limits:** only `application/pdf` in v1, up to `limits.maxFileBytes`. The desktop app already
  refuses PDFs over 50 MB.
- **PDF left out of the sync:** if the person turned PDFs off or the file is over the limit, the
  study is still sent with `pdf_sha256`. The other side shows that the PDF exists but was not
  downloaded.
- **`missingFile`:** the server only answers `invalid` with `missingFile` when there is still an
  open upload of that hash. The client finishes the upload and sends the change again. A hash that
  was never uploaded is accepted and the study has no file on the web (decided on 2026-12-12).
- **On the web:** the file is stored once per project, and each study gets its own copy, because
  the web app deletes the study's PDF when it is replaced or the study is deleted. The hash of the
  PDFs uploaded through the web app is calculated the first time they are served, which can make
  the first sync of a large project slow.

## 8. Versions

- **Path:** `/api/sync/v1`. Breaking changes (changing the meaning of a field, removing an
  endpoint) go to `/v2`.
- **`schemaVersion`:** it lives in `entities.json` (currently `1`) and the client sends it in
  `ALR-Schema-Version`. It goes up with every change to the entities (new field, new entity).
- **Serving the client's version:** the server answers in the format of the version the client
  declared, without fields from newer versions. This is needed because the schemas do not accept
  unknown fields (`additionalProperties: false`). When receiving from an old client, the server
  fills in the new fields with their defaults.
- **Version not in the list:** a version outside `schemaVersions` (from `/meta`) gets
  `409 incompatibleVersion`, and the desktop app asks the person to update it.

## 9. Map for the web app

`entities.json` gives the web table of each entity. The fields with a different name are:

| Entity | Web → contract |
|---|---|
| `project` | `objetivo` → `objective` |
| `study` | `status_duplicados_exclusao` → `duplicates_status`; `status_selecao_inicial` → `initial_status`; `origem_selecao_inicial` → `initial_origin`; `comentario_selecao_inicial` → `initial_comment`; `status_selecao_final` → `final_status`; `comentario_selecao_final` → `final_comment`; `status_extracao` → `extraction_status`; `search_string_id` → `search_string_uuid`; `pdf_path` → `pdf_sha256`/`pdf_size` (hash of the file) |
| `initial_screening`, `final_screening` | `nome` → `name`; `tipo` → `kind`; `data` → `date`; `responsavel_id` → `reviewer_uuid`; `ai_model_id` → `model_id`/`model_name`; `template_id` → `template_uuid`; `initial_calibration_id` → `calibration_uuid` |
| `extraction`, `quality_assessment` | `responsavel_id`/`responsible_id` → `reviewer_uuid`; `type` → `kind`; `ai_model_id` → `model_id`/`model_name` |
| `*_screening_study`, `extraction_study`, `quality_assessment_study` | `total_duration` → `duration_ms`; `evidence` with the uuid instead of the id |
| `screening_*_criterion` | `study_*_criteria_screening`: `initial_screening_id`/`final_screening_id` → `phase` + `screening_uuid` |
| `extraction_field` | table `extraction_data` |
| `extraction_value` | table `study_extraction_data`; `extraction_data_id` → `field_uuid` |
| `quality_score` | table `study_quality_scores` |

Values that change:
- **Type of run:** `Human` → `human`, `AI OpenRouter` → `openRouter`, `AI Local` → `ollama`.
- **References to users:** columns such as `responsavel_id`, `created_by` and `approved_by` become
  the uuid of the reviewer linked to the user in the project.

## 10. What is missing on each side

**Desktop (Phase 8):** implemented (2026-12-13).
- Migration `0009`: `studies.pdf_sha256`/`pdf_size` (calculated on opening for the PDFs that
  already exist), `executor` in the four run tables, `sync_outbox.base_fields` and `last_error`,
  link preferences in `sync_link`, `sync_conflicts.kind`/`remote_rev` and the `sync_history`
  table. `notYetInDesktop` was removed from `entities.json`.
- `ALR-Client-Id` generated once in the settings (`installation_id`).
- AI runs: only processed if the executor is empty or is this installation; otherwise the
  `notExecutor` error says that the run belongs somewhere else.
- `alr-sync`: OAuth with PKCE and loopback, HTTP client with token renewal, outbox compaction,
  push in batches that can be resent, pull, chunked uploads and resumable downloads, cloning and
  linking. Tested against a mock server (`crates/alr-sync/tests/engine.rs`).
- Screens: Settings → Web server, Project → Sync (conflicts, history, preferences), an indicator
  in the project bar and "Download from the server" on the home screen.
- Old outbox entries: the push sends the current values of the row, so `evidence` stored as text
  is sent as an object.
- **Gap:** the API has no revocation endpoint. Disconnecting only deletes the local token;
  revoking it on the server is done in the web app (Settings → Devices).

**Web (section 3.7.6 of the plan, plus what this contract asks for):**
- **Synced tables:** they need `uuid`, SoftDeletes and `rev`. The project needs the revision
  counter. The observers increment the revision on every change and generate the cascading
  tombstones.
- **Reviewers:** a table of reviewers per project, linking a uuid to a `user_id`. The web app
  currently uses `users` directly.
- **Responses per version:** serialize according to `schemaVersion`.
- **Batches:** store the responses by `batchId`.
- **Uploads:** chunked, with storage by hash.
- **Executor:** `executor` column in the runs; the queue jobs skip the runs of a `client:`.
- **OAuth:** Passport with PKCE, `sync` scope, redirect to `127.0.0.1` on any port and a list of
  devices.

## 11. Decisions and open points

Decided (2026-12-10):
- Only the owner creates runs (section 6).
- Each person uses their own API key; a run uses the key of the responsible person (section 6).
- Web templates without a `project_id` (global ones) are not synced.

Decided (2026-12-12):
- The desktop OAuth `client_id` is fixed (section 2).
- A reviewer without a web account cannot be the responsible person or the recorded author of a
  record that is sent: `invalid` with `missingReference` until linked (section 2).
- The `insert` of the project and of the reviewers that `POST /projects` already created is
  accepted and applies the values, instead of `alreadyExists` (section 5.3).
- `missingFile` only while there is an open upload of that hash; a hash that was never uploaded is
  accepted without a file (section 7).
- The owner changes the reviewers that have no account yet (section 6).
- The project is neither created nor deleted by the push: `invalid` with `schema` (section 5.3).
- An executor `client:<id>` must be an installation of the responsible person's account;
  otherwise, `executorMismatch` (section 6).
- Old records without a `custom_id` get one on the first sync (section 5.3).
- Web templates without a `type` are not synced.
- An account linked to several reviewers appears as the first of them (section 6).

Open:
- **Markdown:** out of v1. Reconsider if the difference between the converters gets in the way of
  comparing runs made on different sides.
