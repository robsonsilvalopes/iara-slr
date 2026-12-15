# IARA-SLR Desktop: implementation plan in Rust (Windows and Linux)

> Written while the project was still called AI LitReview and the desktop app had its own repository. Names and paths from that time, such as `ai_litreview_desktop/`, are kept where they describe decisions and records.

Codebase analyzed: `robsonsilvalopes/AI_LitReview` (Laravel 12, MySQL, `database` queue, S3, Blade + Materio/Bootstrap, ApexCharts, DataTables, marked, d3).

## 1. What exists today

| Area | Where it is in Laravel | Approx. size |
|---|---|---|
| Protocol (RQs, ICs, ECs, search strings, PICO/PICOC/PCC/SPIDER... framework) | `ResearchQuestion/Inclusion/Exclusion/SearchString Controller`, `Services/QuestionFramework.php` | ~950 lines |
| Study corpus (Excel/CSV, BibTeX/RIS, manual, bulk PDF upload, duplicates) | `StudyController.php` (2,786 lines), `Services/BibliographyParser.php` | ~3,200 |
| Database search (IEEE Xplore, Scopus, OpenAlex, PubMed) | `Services/DatabaseSearch.php`, `DatabaseSearchController.php` | ~580 |
| Open-access PDFs (OpenAlex, Europe PMC, Unpaywall, Crossref, CORE, `citation_pdf_url`) | `Services/OpenAccessPdf.php`, `Jobs/DownloadStudyPdf.php` | ~520 |
| PDF → Markdown | `scripts/pdf_to_markdown.py` (pymupdf4llm), `Jobs/GenerateStudyMarkdown.php`, `Services/StudyMarkdown.php` | small, but it is a Python dependency |
| Initial and final selection (Human, OpenRouter, Ollama, Likert scale, reasoning effort) | `Initial/FinalScreeningController`, 8 `Process*` jobs, `AiScreeningCriteria.php`, `ReasoningEffort.php` | ~4,000 |
| Sample calibration (recall, kappa, 95% CI bootstrap, Mt19937 seed) | `Services/SampleCalibration.php`, `InitialCalibrationController.php` | ~1,100 |
| Data extraction with highlighted evidence | `ExtractionController`, `ProcessExtraction*` jobs, `ExtractionEvidence.php` | ~1,400 |
| Quality assessment | `QualityAssessment*`, `QualityQuestion*`, `QualityAssessmentAi.php`, `QualityReport.php` | ~800 |
| Prompt templates with `[[...]]` variables | `TemplateController`, `TemplateExamples.php` | ~350 |
| Report, PRISMA 2020 (SVG/PNG flow and 42-item checklist), Sankey | `PrismaFlow.php`, `PrismaChecklist.php`, `PrismaController`, `report*` views | ~1,000 + views |
| XLS export per phase, import/export of the planning JSON | PhpSpreadsheet in 6 controllers, `ProjectImporter.php` | ~600 |
| Review steps and statistics | `ProjectSteps.php`, `ProjectStatistics.php` | ~300 |

About 16.5 thousand lines of domain PHP (not counting Blade views and the Materio template) and 67 migrations (~39 tables, some of which are Laravel infrastructure: `cache`, `jobs`, `sessions`, Pulse).

Note: the README mentions "RAG-based report generation", but in the code the answer to each RQ is a text field (`research_questions.answer`) filled in by the user. There are no embeddings and no retrieval. The plan treats RAG as a new, optional feature (Phase 9b).

## 2. What changes on the desktop

| Web today | Desktop |
|---|---|
| Multi-user, login, collaborators by e-mail, roles | One local user per installation, with no login to use the app. A "reviewer profile" (name, initials) records who decided. When connecting to a web server, the profile becomes the web account, and the roles (owner, collaborator) come from the server. |
| MySQL | SQLite (one file per project, see 3.3) |
| S3 / local disk | Project folder on disk |
| `database` queue + 2 workers | Asynchronous task executor inside the app (tokio), with the queue persisted in SQLite so that it resumes after the app is closed |
| API keys encrypted in the `users` table | Operating system vault (Windows Credential Manager, Secret Service on Linux) |
| Python + pymupdf4llm on the server | Conversion in Rust, without Python (see 3.5) |
| Pulse, Docker, Coolify, Materio demo pages | Removed |

### Working in pairs

A systematic review calls for double screening, and the sample calibration requires **two human screenings** to calculate the kappa. There are two ways:

- **Main one: sync with the web version** (section 3.7). The project lives on the server; each reviewer works on the desktop (offline, if they want) or on the web, and everyone's screenings meet on the server. Kappa, disagreements, and consolidation use the server's data.
- **Alternative, without a server:** each reviewer exports their screenings to an `.alr-screening.json` file (decisions, comments, reviewer, date); the owner imports it and it appears as one more screening, "Human – Reviewer B". This is for those who do not use the web version.

The sync also requires work on the web version (sync API, section 3.7.6), done later. The desktop must be prepared for it from the start: global identifiers, change tracking, and tombstones in the schema since Phase 0.

## 3. Architecture

### 3.1 Stack

| Layer | Choice | Why |
|---|---|---|
| Desktop shell | **Tauri 2** | Small binary, Windows (WebView2) and Linux (WebKitGTK), ready-made installers, signed updater. Allows reusing the interface logic that is already HTML/JS (marked, ApexCharts, tables). |
| Interface | **Svelte 5 + TypeScript + Vite** (decided), Bootstrap 5 or Tailwind | Light, without a heavy runtime. |
| Database | **SQLite through `sqlx`** (embedded migrations, queries checked at compile time) | Single file, transactions, FTS5 for text search. |
| HTTP | `reqwest` (rustls) + `tokio` | OpenRouter, Ollama, bibliographic APIs, PDFs. |
| JSON / validation | `serde`, `serde_json`, `schemars` | Schemas of the AI responses. |
| XLSX | `rust_xlsxwriter` (writing), `calamine` (reading Excel/CSV), `csv` | Replaces PhpSpreadsheet. |
| PDF → text | `pdfium-render` (PDFium, BSD/Apache license) | See 3.5. |
| PDF viewing | **pdf.js** in the frontend | WebKitGTK on Linux does not show embedded PDFs; pdf.js works the same on both systems. |
| Markdown | `marked` in the frontend (already used), `pulldown-cmark` in Rust when needed | |
| Charts | ApexCharts (already used), d3-sankey for the flow | Reuses what exists. |
| Secrets | `keyring` crate | Fallback: file encrypted with `age`/password when there is no Secret Service (some Linux environments). |
| Logs | `tracing` + rotating file in the data directory | |
| Reproducible randomness | `rand_mt` (Mt19937) | See 3.6. |

### 3.2 Cargo workspace

```
ai_litreview_desktop/
├── Cargo.toml                  (workspace)
├── crates/
│   ├── alr-domain/     types, rules, prompt building, response parsing,
│   │                   metrics (kappa, recall, bootstrap), PRISMA, steps — no IO
│   ├── alr-store/      SQLite: migrations, repositories, task queue
│   ├── alr-llm/        OpenRouter and Ollama clients, model catalog, cost/tokens
│   ├── alr-sources/    IEEE, Scopus, OpenAlex, PubMed; open-access PDF search
│   ├── alr-pdf/        PDF → Markdown, locating evidence in the text
│   ├── alr-io/         BibTeX/RIS/Excel/CSV, XLSX exports, project JSON
│   ├── alr-config/     app settings (settings.json), recent projects, keys in the OS vault
│   ├── alr-jobs/       executor: persisted queue, concurrency, cancellation, progress
│   └── alr-sync/       client of the sync API with the web: authentication,
│                       pull/push of changes, files, conflicts
├── app/
│   ├── src-tauri/      Tauri commands (thin layer over the crates), progress events
│   └── ui/             Svelte + TS
├── sync-api/           sync API contract (OpenAPI + JSON Schema),
│                       shared with the web version
└── tests/fixtures/     PDFs, .bib, .ris, AI responses, vectors generated by PHP
```

Rule: `alr-domain` depends on neither network nor database. It is where most of the tests live and what guarantees parity with the web version.

### 3.3 Data on disk

One project = one folder:

```
My SLR.alrproj/
├── project.db          SQLite (WAL)
├── pdfs/S1.pdf ...
├── markdown/S1.md ...
└── exports/
```

- Library of recent projects and settings in `%APPDATA%\AILitReview` / `~/.config/ailitreview` (`directories` crate).
- Copying or compressing the folder transfers the whole project. "Export package (.zip)" and "Open package" in the interface.
- Schema: port the domain tables from MySQL to SQLite, consolidating the 67 migrations into a clean initial schema. Rename the mixed Portuguese fields once and for all (`status_selecao_inicial`, `responsavel`, `tipo`, `origem_selecao_inicial`) to a single standard, keeping a name map for the sync with the web version.
- **Prepared for syncing from the start** (cheap now, expensive later): every domain table has a `uuid` (UUIDv7, generated where the record is created, and the key used between systems), `created_at`, `updated_at`, `updated_by`, `deleted_at` (tombstone instead of deletion), and `server_rev` (server version, null if never synced). The repository layer records each local change in a `sync_outbox` table, even before syncing exists.
- `project.db` also holds `sync_link` (server, remote project, cursor of the last pull) and `sync_conflicts`.

### 3.4 Background tasks

Replaces the Laravel queue and the 16 jobs.

- `tasks` table (type, target, state, attempts, error, payload) and a tokio executor with one `Semaphore` per provider (e.g. OpenRouter 4–8 at a time, Ollama 1–2, PDF downloads 4).
- When the project opens, `running` tasks go back to `pending` and are resumed.
- Cancellation per screening/extraction (`CancellationToken`), "reprocess only pending" as today.
- Progress sent to the interface through Tauri events; no polling.
- Retries with backoff for 429/5xx; respect `Retry-After`.
- The "batch + study" job pairs (`ProcessOpenRouter` + `ProcessOpenRouterStudy`, etc.) become a single task type per study, parameterized by phase (initial, final, extraction, quality) and provider (OpenRouter, Ollama). This removes the duplication among the 8 screening and extraction jobs.

### 3.5 PDF → Markdown without Python

pymupdf4llm is Python and PyMuPDF is **AGPL**. Packaging Python in an installer is heavy, and the license would force the whole app to be AGPL.

Plan:
1. `alr-pdf` uses PDFium (`pdfium-render`) to extract characters with position, font, and size, and generates Markdown with heuristics: reading order in columns, headings by font size, removal of repeated headers/footers, joining of hyphenated words, simple tables.
2. The PDFium library goes in the installer (ready-made binaries from `bblanchon/pdfium-binaries` for win-x64 and linux-x64).
3. **Measured acceptance criterion**: use the same test as the README (3 studies, 23 fields, 136 of 138 passages located with the pymupdf4llm Markdown). The Rust version must locate at least the same number of passages in those studies, and the final screening must read the text without relevant loss in a corpus of ~30 real PDFs.
4. Plan B, if the criterion is not met: an optional external converter configured by the user (path to an executable), not included in the installer.
5. Scanned PDFs still have no Markdown and stay pending, as today. OCR is out of v1.

### 3.6 Parity of results with the web version

Things that must give the same result, bit for bit or almost:

- **Draw of the calibration sample**: PHP uses `Random\Randomizer(new Mt19937($seed))->shuffleArray()`. Reimplement the same algorithm (Mt19937 + the range reduction that PHP uses) so that the same seed draws the same studies. Generate test vectors by running PHP.
- Prompt building: order of the replacements (`[[pico]]` before the study's text), `IC1 - text` format, `[[jsondata]]`, `[[qualityquestions]]`.
- Reading of the responses (`AiScreeningCriteria`: a criterion applies with a score of 6 or 7; a response that cannot be interpreted counts as inclusion in the calibration).
- Metrics: Cohen's kappa, recall, precision, accuracy, 95% CI bootstrap, seals (approved, borderline, rejected, insufficient sample).
- PRISMA counts and rules of the steps (`ProjectStatistics`, `ProjectSteps`).
- Locating evidence (ignore line breaks, hyphenation, accents, punctuation, Markdown symbols; match by start and end).

For each item: fixtures generated by the PHP version and golden tests in `alr-domain`. With the sync, parity is no longer just desirable: kappa, PRISMA, and consolidation calculated on the web and on the desktop over the same data must match.

### 3.7 Sync with the web version

Goal: the same project exists on the web server and on one or more desktops. Two reviewers (web + desktop, or two desktops) do the double review over the server's data. The desktop keeps working offline and sends what it did when there is a connection.

#### 3.7.1 Where it is configured

**Settings → Web server** (applies to the whole app):

| Item | Detail |
|---|---|
| Servers | List of servers (e.g. production and staging), each with a name and URL. HTTPS required, except on `localhost`. |
| Test connection | Calls `GET /api/sync/v1/info`; shows the server's name and version and whether the API version is compatible with this app. |
| Connect account | Opens the default browser on the web's "Authorize desktop app" page (OAuth flow with PKCE; the app listens on a free port of `127.0.0.1` to receive the code). The access and refresh tokens are kept in the OS vault. |
| Connected account | Name and e-mail of the account, connection date, **Disconnect** button (revokes the token on the server and deletes it from the vault). |
| Network | Use the system proxy (default), manual proxy, additional CA certificate (institutional networks that inspect HTTPS). |
| Defaults for new links | Sync mode and what to sync (below), so as not to repeat them in each project. |

**Project → Sync** (per project):

| Item | Detail |
|---|---|
| Link | **Download project from the server** (lists the projects the account owns or collaborates on and creates the `.alrproj` folder) or **Send this project to the server** (creates the remote project; only for local projects not linked yet). |
| Mode | Manual (**Sync now** button), automatic (when opening and closing the project and every N minutes), or paused (offline). |
| What to sync | Planning; studies and metadata; decisions, screenings, extractions, and quality assessments; PDFs (yes/no, size limit per file); Markdown (download or regenerate locally); raw AI inputs and outputs (can be large). |
| State | Last sync, pending local changes, remote changes received, conflicts to resolve, file transfers in progress. |
| History | Record of each sync (when, how much went up and down, errors). |
| Unlink | Keeps the local copy as an independent project. |

An indicator in the project bar shows the state (synced, pending, offline, conflict, error) and leads to this screen.

#### 3.7.2 Protocol

- Versioned API at `/api/sync/v1`, described in `sync-api/` (OpenAPI + JSON Schema). Both sides are tested against the same contract.
- **Clone:** `GET /projects/{uuid}/snapshot` returns the current state and a cursor.
- **Receive (pull):** `GET /projects/{uuid}/changes?since={cursor}` returns the changes in server revision order (including tombstones) and the new cursor.
- **Send (push):** `POST /projects/{uuid}/changes` with a batch of the `sync_outbox`, each record with the `server_rev` it was based on and a batch id (repeating the request duplicates nothing). The response says, per record, accepted (with the new `server_rev`) or conflict (with the server's version).
- Order of each sync: push, then pull. Remote changes that touch records with a pending local change go through the conflict rules.
- **Files** (PDF, Markdown): identified by SHA-256; only transferred when the hash changes; upload and download resumable in parts; in parallel with the rest and without blocking the interface.

#### 3.7.3 Who can change what (avoids most conflicts)

Mirrors the web's rules:

| Data | Who changes it | Consequence |
|---|---|---|
| Decisions of a human screening | Only the reviewer who owns that screening | Two reviewers never write to the same record; double review does not cause conflicts. |
| Consolidated decision of the study (include/exclude in the phase) | Project owner | Conflict only if the owner changes the same study in two places. |
| Protocol, criteria, templates, extraction fields, quality questions | Owner (collaborators can see them) | Same. |
| AI screening, extraction, or assessment | Whoever runs it (the desktop that created it or the server) | Each AI run has an **executor**; only the executor processes the studies, and the results go up when it finishes. Avoids processing and paying twice. |
| API keys (OpenRouter, Scopus...) | Not synced | They stay in each machine's vault. |

The server validates the permissions; the desktop only uses them to enable or disable screens.

#### 3.7.4 Conflicts

- Field-by-field merge: changes to different fields of the same record are combined without asking.
- Same field changed on both sides since the last common version: goes to **Conflicts to resolve**, showing both values, who changed them, and when; the user chooses "keep mine" or "use the server's". Until it is resolved, the record does not go up.
- Record deleted on one side and edited on the other: conflict, with the option to restore.
- Readable codes (`S12`, `IC3`, `RQ2`) created offline can collide. In a linked project, a code created offline is provisional and the server confirms it or assigns the next free one; the change appears in the history.

#### 3.7.5 Double review in practice

1. The owner creates the project and the human screening of reviewer A; reviewer B downloads the project to their desktop.
2. Each one does their screening (B can work offline) and syncs.
3. Kappa, disagreements, and the sample calibration now see both screenings, on the web and on the desktop.
4. The owner resolves the disagreements and consolidates the decisions; the others receive them at the next sync.

#### 3.7.6 What the web version needs (Laravel work, done later)

- Migrations: `uuid`, `deleted_at` (SoftDeletes), a revision counter per project, and `rev` in the synced tables; fill in `uuid` in the existing records.
- Model observers to increment the revision on every change made by the web itself, not only through the API.
- App authentication: OAuth 2 server with Authorization Code + PKCE for a public client (Laravel Passport), `sync` scope, redirect to `http://127.0.0.1` with any port (RFC 8252), refresh tokens, and the "Authorize desktop app" page, with a list of connected devices and revocation in the profile.
- Endpoints of 3.7.2 following the `sync-api/` contract, with the rules of 3.7.3.
- File storage by hash (S3) and upload in parts.
- Executor of the AI runs: the server's jobs ignore screenings whose executor is a desktop.
- Contract tests using the same examples from `sync-api/`.

## 4. Phases

Estimates for 1 full-time developer familiar with Rust. Each phase ends with something usable.

### Phase 0 — Foundation (1–2 weeks)
- Cargo workspace, Tauri 2 + Svelte, MIT `LICENSE`, CI on GitHub Actions (`windows-latest` and `ubuntu-22.04` matrix), `clippy`, `rustfmt`, tests, `cargo-deny` for licenses and vulnerabilities.
- Initial SQLite schema with the sync fields (`uuid`, `updated_at`, `updated_by`, `deleted_at`, `server_rev`) and the `sync_outbox` written by the repository layer; embedded migrations; create/open/close project (`.alrproj` folder), list of recents.
- Base layout: project side menu, "Review steps" menu, space reserved for the sync indicator.
- Settings: keys in the OS vault, Ollama URL, contact e-mail. The Settings are organized in sections to receive **Web server** in Phase 8; in v1 that section does not appear.
- **Delivery:** the app installs and opens on both systems and creates an empty project.
- **State (2026-12-07):** implemented and checked on Windows 11: create, open, and close a project, general project information, recents, settings, keys in the Credential Manager, interface in pt-BR and English, NSIS and MSI installers generated. Pending: run the CI on GitHub and test on Linux (build, Secret Service vault, AppImage/deb/rpm); fallback of keys in an encrypted file when there is no vault on Linux; MSI installer only in English.

### Phase 1 — Planning (2–3 weeks)
- Protocol, RQs, ICs, ECs, search strings (with a linked API database).
- Question framework (PICO, PICOS/PICOT, PICOC, PCC, SPIDER, PEO, custom), generation of draft strings (generic, Scopus, IEEE, PubMed, OpenAlex) with a date range.
- Prompt templates per phase, "Insert example", copy from another project.
- Export/import the planning JSON **in the same format as the web version** (compatible both ways).
- Review steps and statistics.
- **Delivery:** a web project can have its planning imported into the desktop.
- **State (2026-12-07):** implemented and checked on Windows 11:
  - screens for the framework (with drafts per database and "Use as new search string"), search strings, RQs, ICs, ECs, and templates by type (clickable variables, "Insert example", warning for a required variable, copy from another project);
  - export and import of the web's JSON, and creation of a new project from an exported file;
  - steps menu with the state of each one.
  - The quality questions and the calibration thresholds are already stored and travel in the JSON; their screens are left for Phases 6 and 4.
  - The export → import → export round trip has an automated test.
  - Pending: import into the desktop a file exported by the real web app and export it back to the web, to confirm compatibility with production data.

### Phase 2 — Study corpus (3–4 weeks)
- Study table with filters (database, phase, calibration, extracted), virtual pagination for thousands of rows.
- Excel/CSV and BibTeX/RIS import (port of `BibliographyParser`, including LaTeX accents), manual entry.
- PDFs: attach, replace, bulk upload with matching by name (`S1.pdf`); conversion to Markdown in the background (`alr-pdf`).
- Duplicate removal.
- Search in IEEE, Scopus, OpenAlex, PubMed with "load more / load all (up to 2,000)" and "select those not in the project".
- **Delivery:** complete corpus built on the desktop.
- **State (2026-12-07):** split into 2a (corpus, PDFs, duplicates), 2b (API search), and 2c (PDF → Markdown).
  - **2a implemented and checked on Windows 11:**
    - virtual table with search, filters, and natural sorting (3,003 studies without freezing);
    - CSV/Excel, RIS, and BibTeX import with a preview, ignored rows, and LaTeX accents;
    - manual entry and editing;
    - PDFs: attach/replace/remove, bulk by name (`S1.pdf`), and manual assignment of those that do not match;
    - duplicates screen with a side panel, criteria, "Save and next", automatic removal (creates the EC "Duplicate Study"), "Include the undecided", and an XLSX spreadsheet of those included.
  - The study fields were renamed to English; the map to the web is in the `0003_studies.sql` migration.
  - **2b implemented and checked on Windows 11:**
    - `alr-sources` crate (reqwest + rustls/ring, without OpenSSL or aws-lc) with IEEE, Scopus (COMPLETE falling back to STANDARD), OpenAlex, and PubMed (esearch + efetch), with the web's page sizes, limits, and normalization;
    - "Search the databases" screen: editable string, keys in the system vault, load more / load all (up to 2,000, with stop), "Already in the project" by DOI or title, hide existing, select the new ones, and add them as studies ("OpenAlex API", etc., linked to the string);
    - tested with OpenAlex in the interface (900 studies added in 3.8 s) and the HTTP 403 error of a fake IEEE key; PubMed only through the example `cargo run -p alr-sources --example live`; Scopus and IEEE not tested with real keys yet.
  - **2c implemented and checked on Windows 11 (2026-12-08):**
    - `alr-pdf` crate: PDFium (chromium/8179, BSD/Apache) through `pdfium-render`, loaded at run time; layout in pure Rust (columns and sidebars, headers/footers and page and line numbers removed, headings by size/bold/numbering, bold/italic/superscript, hyphenation, simple tables, paragraphs that continue across columns and pages);
    - `scripts/fetch-pdfium.sh` downloads the library with a pinned SHA-256 to `app/src-tauri/pdfium/` (outside git), which goes into the installer as a resource;
    - background queue: writes `markdown/<pdf>.md` and `studies.md_path`; failures (no text, password-protected, unreadable, missing file) go into `markdown_failures`, local only; status on the studies screen, "See text", "Extract again", and "Try again";
    - compared with pymupdf4llm 1.28.2 (the web's) on 13 varied PDFs: 516 of 520 sentences of the reference found in our text; 0.05–0.5 s per PDF against 3–28 s.
  - Limitations: tables simpler than pymupdf's; a scanned PDF has no text (OCR out of v1); Linux not tested yet.

### Phase 3 — Executor and AI clients (2 weeks)
- `alr-jobs` (3.4) and `alr-llm`: OpenRouter (model catalog with a 6 h cache, `reasoning.supported_efforts`, tokens, reasoning tokens, cost in USD) and Ollama (`/api/chat`, list of local models).
- Screen of available models.
- **Delivery:** test calls and queue working, with cancellation and resuming.
- **Status:** implemented and checked on Windows 11 (2026-12-08).
  - `alr-llm` (reqwest + rustls/ring):
    - OpenRouter with the same body as the web's job (default temperature 0.7, `reasoning.effort`), tokens, reasoning tokens, cost, and errors inside a 200 response;
    - Ollama with `/api/chat` without streaming and `/api/tags`;
    - the effort levels were ported from `ReasoningEffort.php`, with the same test cases, to `alr-domain::llm`.
  - `alr-jobs`:
    - queue in the project's `tasks` table (local only, migration `0005`);
    - limit per provider (OpenRouter 4, Ollama 1);
    - new attempt on 429/5xx/network with `Retry-After` (up to 300 s) or a growing wait (2 s to 60 s), up to 5 attempts;
    - cancel a group (including the running tasks), reprocess failures;
    - when the project closes, the tasks in progress go back to the queue and are resumed when it opens;
    - progress through the `tasks-changed` event.
  - "AI models" screen:
    - "My models" lives at the app level (`models.json` in the configuration folder), not in the project; on the web it is per user (`available_models`);
    - Ollama: installed models, with a warning when it does not respond;
    - OpenRouter: catalog with a 6 h cache in memory and on disk, search, sorting, and filters;
    - model test with the response, tokens, cost, time, and raw JSON.
  - The queue was checked by tests (mock server with 429 and `Retry-After`, cancellation, shutdown, and resuming). The AI screening of Phase 4 is the first screen that puts tasks in it.
  - Not tested yet: a real OpenRouter call with a key and a running Ollama.

### Phase 4 — Initial selection and calibration (3–4 weeks)
- Human, OpenRouter, and Ollama screenings; `all`/`sample`/`rest` scope; temperature and reasoning effort fixed after creation.
- Study window with decision, comment, Likert per criterion, comparison of several AI outputs, "include all N/A" with confirmation.
- Sample calibration in the 6 steps, with thresholds per project.
- Export/import screenings between reviewers (section 2).
- XLS of the phase (with the "Screening" sheet of the configuration and the column with the source of the decision).
- **Delivery:** complete initial selection, including the kappa between two reviewers.
- **Status:** implemented; backend covered by tests, interface checked on Windows 11 with a test project (2026-12-08). Missing: a real call to a model and checking the draw with PHP vectors.
  - Database (migration `0006`): screenings, responses per study, criteria marked per screening, calibration, and sample studies; `studies.rowid` preserved, because the draw shuffles the ids like the web. The migrations run on a connection with foreign keys off and check `PRAGMA foreign_key_check` at the end (sqlx 0.8 does not accept `-- no-transaction` on SQLite).
  - Human, OpenRouter, and Ollama screenings, with `all`/`sample`/`rest` scope; model, template, temperature (0.1 if empty), and effort fixed after creation; effort validated against the model's levels.
  - AI screening in the Phase 3 queue (type `initialScreening`, group = screening): the template's prompt with the criteria, Likert scores per criterion, decision, tokens, cost, duration, and error; "process pending", "reprocess all", and cancel.
  - Studies tab: decision of the study or of a human screening, criteria, comment, previous/next, filters by decision, calibration (sample, rest, disagreements, review, AI), and by screening; every screening of the study, with the AI's response (scores, raw, and prompt); "include the undecided" asks for a second confirmation if there are studies flagged for review.
  - Screenings tab: progress, cost, queue, change the date, delete, XLSX of the screening ("Studies" and "Screening" sheets), kappa and 2×2 matrix between two screenings.
  - Exchange between reviewers: `.alr-screening.json` file; the import matches studies by uuid, DOI, and normalized title, and criteria by code, and importing again updates the same screening.
  - Calibration in the 6 steps, with thresholds per project: draw with a seed (PHP's Mt19937 and `shuffleArray` ported), enlarge and delete the sample, reference, kappa between the first two human screenings, metrics with a 95% bootstrap CI (calibration seed + screening number), seals and reasons, suggestion, apply to the rest with 1 to 3 runs (confirmation for "borderline"), consolidate without overwriting human decisions and with the summary and the reasons for review.
  - XLSX of those included with the "Decision source" column.
  - Parity of the draw: `scripts/php/random_vectors.php` generates the PHP vectors; `cargo test -p alr-domain --test php_parity` checks them when the file `crates/alr-domain/tests/fixtures/php_random.json` exists.

### Phase 5 — Final selection and open-access PDFs (2–3 weeks)
- Final screening with `[[fullstudy]]`, PDF (pdf.js) and Article (Markdown) tabs.
- Open-access PDF search by DOI, with the same rules (no gray literature, only published/accepted versions) and the list of links to open in the browser when the publisher blocks the download.
- **Delivery:** complete final selection.
- **Status:** implemented; backend covered by tests and the PDF search checked against the real APIs (OpenAlex/Crossref) with one open DOI and one blocked (2026-12-10). Missing: checking the interface on Windows 11 with the test project and a real call to a model.
  - Database (migration `0007`): `final_screenings` and `final_screening_studies`, the same as those of the initial selection without scope or calibration. There is a single screening code, parameterized by phase.
  - Final screening only over the studies included in the initial selection; `[[fullstudy]]` gets the PDF's Markdown and `[[abstract]]` is left empty. A study without text stores an empty response (cost 0) and stays pending; text still being extracted becomes a new attempt. For Ollama, `num_ctx` 32768.
  - The step is done when every study included in the initial selection has a final decision. Table, filters, decision of the study or of a human screening, XLSX of the screening and of those included ("Final Selection" sheet), and exchange of screenings between reviewers (`phase` in the file; old files count as from the initial selection).
  - Study panel with Data, PDF (pdf.js 6, loaded on demand; pages drawn on scroll, zoom), and Article (the text the AI receives) tabs.
  - Open PDF search through the queue (type `openAccessPdf`, 4 in parallel): Crossref discards gray literature; OpenAlex (and Europe PMC through the PMCID) and Unpaywall (with the contact e-mail) confirm the open published/accepted version; only then come Crossref, CORE (with a key), and the DOI page (`citation_pdf_url`). Up to 50 MB and only files that start with `%PDF`. When the publisher blocks, the screen lists the links to open in the browser and offers the bulk PDF upload.

### Phase 6 — Extraction and quality assessment (3–4 weeks)
- Extraction fields, human and AI extractions with `_evidence`, color highlights in the article, legend, and "show in the article".
- Quality assessment (optional phase): questions with a dimension and scores, human and AI assessments, total per study, Excel.
- **Delivery:** extraction and quality with the same outputs as the web.
- **Status:** implemented; backend covered by tests (`crates/alr-store/tests/appraisal.rs`) (2026-12-10). Missing: checking the interface on Windows 11 with the test project and a real call to a model.
  - Database (migration `0008`): `extraction_fields`, `extractions`, `extraction_studies`, `extraction_values`, `quality_assessments`, `quality_assessment_studies`, and `quality_scores`. Extraction and quality share the run code (`RunPhase`), the queue (types `extraction` and `qualityAssessment`, group = run), and the creation (the same dialog as the screenings, without scope or reasoning effort).
  - Only those included in the final selection. Prompts with the web's replacements (`[[jsondata]]`, `[[qualityquestions]]`, `[[fullstudy]]`); for Ollama, `num_ctx` 20000. Without full text: empty row (cost 0) and the study stays pending.
  - Responses: fields by code (`ED<n>`) or by name, values converted as in PHP; scores that are not an option become null with the warning "Score given by the AI is not one of the options" in the justification; `_evidence` with up to 5 passages of 600 characters per field or question.
  - Deliberate differences: unique field codes; an empty code when editing generates the next one; fields in natural order.
  - Screen: tabs for fields/questions (with an options editor) and runs (progress, process pending/all, cancel, XLSX, delete). The run's screen has the list of studies, the form (Yes/No/N/A, number, or text; score options, justification, and total), and the reader with Article and PDF tabs. In the Article, the Markdown is built without `innerHTML` and the AI's passages are highlighted by color, with a legend (found/total), on/off, and "show in the article" (port of the web's `extraction-evidence`).
  - Spreadsheets: "Extraction Data" (`Study ID`, `Study Name`, `name (code)`) and "Quality assessment" (scores, Total, Maximum, justifications) plus the "Questions" sheet.

### Phase 7 — Report and PRISMA (2–3 weeks)
- Report on screen and for printing (generate the PDF through the WebView's printing or HTML → PDF), calibration and quality sections.
- PRISMA 2020 diagram with manual adjustments, SVG and PNG export; 42-item checklist with "Recorded in the tool" and XLSX export; Sankey.
- **Delivery:** functional parity with the web version (v1.0 candidate).
- **Status:** implemented; backend covered by tests (`crates/alr-domain/src/prisma.rs` and `crates/alr-store/tests/report.rs`) and interface checked on Windows 11 with the test project (2026-12-10). Not tested in the interface: the print dialog, the save HTML dialog, and the confirmation of "Restore".
  - No migration: the diagram uses `project.prisma_flow` and the checklist `project.prisma_checklist`, in the same JSON as the web (`{"numbers":{...},"reasons_text":""}` and `{"<id>":{"status","location","notes"}}`).
  - Diagram: numbers calculated as in `PrismaFlow.php` (databases in order of first occurrence, exclusion reasons by count and natural code, "No reason recorded"), warnings (not deduplicated, screening or assessment pending, not retrieved, several reasons), and SVG with the same layout as PHP. Up to 12 adjustable numbers and the text of the reasons; adjusted ones appear marked. Exports SVG (with a title) and PNG (canvas at scale 2).
  - Checklist: 42 items in English, status, location, and notes; "Recorded in the tool" with the text the project already documents (items 4–11, 16a, 16b, 17, and 18); XLSX with merged sections and the citation. The step is done with all 42 answered.
  - Report: answers to the RQs (step done when all have an answer) and a document with the protocol, strings, criteria, RQs, reviewers, Sankey, PRISMA diagram, studies, duplicates, selections (with screenings and calibration), extraction, and quality. Printing uses the WebView's printing (only the document); "Save HTML" writes a standalone file.
  - The diagram and the checklist are in English, as on the web, because they go into the manuscript; the interface is translated.

### Phase 8 — Sync with the web (4–6 weeks on the desktop)
Depends on the web's API (3.7.6). The `sync-api/` contract is written before, right after Phase 0, so that the web and the desktop move forward in parallel; until the API exists, `alr-sync` is tested against a mock server generated from the contract.
- Settings → Web server and Project → Sync (3.7.1), with a state indicator in the project bar.
- Account connection through the browser (OAuth with PKCE and redirect to `127.0.0.1`); tokens in the OS vault, automatic renewal; on disconnecting, the local token is deleted (revoking it on the server is done on the web).
- Clone, push/pull, files by hash with resumable transfer, automatic sync.
- Conflicts screen and sync history.
- Executor of the AI runs respected on both sides.
- The exchange of screenings by file (section 2) is still available for those who do not use a server.
- **Delivery:** double review between web and desktop over the server's data. "Download project from the server" also solves the migration of those who already use the web, so a direct MySQL importer is no longer needed.
- **Status:** implemented on the desktop (2026-12-13): migration `0009`, sync in `alr-store` (compacted outbox, application of the pull, conflicts, history), the `alr-sync` crate (OAuth PKCE over loopback, client, push/pull, resumable files by hash, cloning and linking, tested against a mock server in wiremock), automatic sync and sync before closing, executor respected, and the screens (Web server, Sync, indicator, Download from the server). Missing: the end-to-end test with the web's real API; disconnecting does not revoke on the server, because the API does not have that endpoint (revocation is done on the web). Before that: contract written in `sync-api/` (2026-12-10): OpenAPI 3.1, JSON Schemas of the 27 entities and of the messages, valid and invalid examples, and the rules for merging, permissions, outbox compaction, files, and versions (`sync-api/README.md`). The `alr-sync` crate exists only with the contract tests (`cargo test -p alr-sync`); `alr-store` checks the table columns against the contract (`sync_contract`). Adjustment made on the desktop: JSON columns (`evidence`, `prisma_flow`, `prisma_checklist`) go to the outbox as JSON values. Decided with the user: only the owner creates runs; each person uses their own API key (an AI run uses the key of the responsible person, never that of another account); the web's global templates are not synced.

### Phase 9b — Extras (optional, after v1)
- Real RAG to answer RQs: split the Markdown of the included studies into passages, embeddings through Ollama (`/api/embed`) or OpenRouter, local vector search (`sqlite-vec`), answers citing the studies.
- Optional OCR for scanned PDFs.

### Phase 9 — Distribution (1–2 weeks, in parallel with 7)
- **Windows:** NSIS and MSI installers, WebView2 through the bootstrapper, code signing (Authenticode; without it SmartScreen warns on installation).
- **Linux:** AppImage, `.deb`, and `.rpm`; build on Ubuntu 22.04 for an old enough glibc; Flatpak later, if there is demand.
- PDFium packaged as a resource per platform.
- `tauri-plugin-updater` with signed updates published in GitHub Releases.
- Manual tests on Windows 10/11, Ubuntu 22.04/24.04, and Fedora.
- **Status:** in progress (2026-12-14). Ready since Phase 0: NSIS/MSI/AppImage/deb/rpm targets, WebView2 bootstrapper, and PDFium as a resource (`scripts/fetch-pdfium.sh`, pinned SHA-256). Done now: `tauri-plugin-updater` with a signing key (public in `tauri.conf.json`, private in the GitHub secrets), new version notice and "Check for updates" in Settings, and the `release.yml` workflow (`v*` tag → draft Release with installers and `latest.json`). Decided with the user: no Authenticode signing for now (the workflow is ready to receive it) and the repository becomes public for the updater. Phase 9b (RAG, OCR) will not be done. Missing: the first test release and the manual tests on the systems.

**Estimated total on the desktop:** 21–30 weeks until v1.0, without syncing (phases 0–7 and 9, decided); the sync (Phase 8, 4–6 weeks) comes in a following version. The work on the web (3.7.6) is separate; initial estimate of 4–6 weeks, to be refined when the contract is written.

## 5. Tests

- `alr-domain`: golden tests against fixtures generated by PHP (section 3.6). Convert the existing tests (`ReasoningEffortTest`, `ScreeningReasoningEffortTest`).
- HTTP clients: `wiremock` with recorded responses from OpenRouter, Ollama, IEEE, Scopus, OpenAlex, PubMed, Unpaywall, Crossref, CORE.
- `alr-store`: temporary SQLite database per test.
- Interface: Playwright against the Tauri build (or `tauri-driver` + WebDriver) in the main flows.
- Reference corpus: a small real project (≈50 studies, 10 PDFs) run on both versions, comparing PRISMA counts, consolidated decisions, XLS, and located evidence.

## 6. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| PDFium's Markdown worse than pymupdf4llm's | The AI reads the full text worse; less evidence located | Measured acceptance criterion (3.5), plan B with an external converter |
| PyMuPDF's AGPL license | Would force the app to be AGPL if packaged | Do not package PyMuPDF |
| WebKitGTK differences on Linux (PDF, fonts, printing) | Screens and report differ between systems | pdf.js, embedded fonts, test printing early (phase 0) |
| Secret Service missing on some Linux systems | Keys are not saved | Fallback with an encrypted file |
| Parity of the Mt19937 draw | Calibration not reproducible between versions | PHP test vectors |
| `StudyController` with 2,786 lines and scattered rules | Rules forgotten in the port | Inventory of routes (146) and rules before phase 2; one checklist per route |
| Desktop and web schemas diverging over time | Sync breaks with each version | `sync-api/` contract versioned and tested on both sides; the app refuses to sync with an incompatible API version and says so |
| Different calculations between web and desktop | Different kappa or PRISMA for the same data | Parity fixtures (3.6) running on both sides |
| Frequent conflicts confusing the user | Loss of decisions or giving up on syncing | Ownership per reviewer (3.7.3) removes the common case; field-by-field merge; nothing goes up without being resolved |
| Volume of PDFs in the first sync | Slow cloning | Option not to download PDFs, resumable background transfer, Markdown regenerated locally |
| Delay in the web's API | Phase 8 stopped | Mock server from the contract; the desktop v1 already ships without syncing (decided) |
| Browser sign-in blocked (local firewall refusing the port on `127.0.0.1`, no default browser on minimal Linux) | The user cannot connect | Clear message with the address to open by hand; test on Windows with common antivirus software and on Linux without `xdg-open` configured |
| No code signing on Windows | SmartScreen warnings | Budget for a certificate or Azure Trusted Signing |

## 7. Decisions to confirm before starting

1. ~~Frontend?~~ **Decided (2026-12-07):** Svelte 5 + TypeScript.
2. ~~Storage?~~ **Decided (2026-12-07):** one file per project (`.alrproj` folder with `project.db`, PDFs, and Markdown, section 3.3).
3. ~~Sync in v1?~~ **Decided (2026-12-07):** v1.0 ships without syncing; working in pairs in v1 uses the exchange of screening files. The sync (Phase 8) comes in a following version, when the web's API exists. The schema has been prepared for it since Phase 0.
4. ~~Desktop authentication on the web?~~ **Decided (2026-12-07):** browser sign-in (OAuth with PKCE and redirect to `127.0.0.1`). No option to paste a token.
5. ~~License?~~ **Decided (2026-12-07):** MIT, the same as the web version. Consequence: no strong copyleft dependency (GPL/AGPL) can go into the distributed app, which confirms leaving PyMuPDF out (section 3.5). The CI runs `cargo-deny` (allowed licenses: MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, Unicode) and `license-checker` in the frontend; the installer includes a generated `THIRD_PARTY_LICENSES` file (`cargo-about`), with the licenses of PDFium and pdf.js.
6. **Signing certificate** for Windows. *(open)*

## 8. Next steps

1. Decide on the signing certificate for Windows (the only open item of section 7; it does not block the start, only Phase 9).
2. Take the inventory of the 146 routes and of the business rules of the controllers (mainly `StudyController`, `InitialScreeningController`, `FinalScreeningController`), marking what goes to `alr-domain`.
3. Generate the parity fixtures from the PHP version (prompts, parsing, metrics, draw, PRISMA).
4. One-week proof of concept of `alr-pdf` with 10 real PDFs, comparing with pymupdf4llm. It is the largest technical risk and decides whether the plan goes on without Python.
5. Start Phase 0 already with the sync fields in the schema.
6. ~~Write the `sync-api/` contract (OpenAPI) together with the planning of the web change, so that both sides go on in parallel.~~ **Done (2026-12-10):** see `sync-api/README.md`.
