# IAra-slr Desktop

**IAra-slr Desktop** is an app for Windows and Linux that supports **AI-assisted Systematic Literature Reviews (SLRs)** in Software Engineering and related fields. It covers the whole process: **protocol**, **study import and search**, **duplicate removal**, **initial and final selection**, **data extraction**, **quality assessment**, and a **report with PRISMA 2020**. Large Language Models (LLMs) are optional and come from [OpenRouter](https://openrouter.ai) (hundreds of cloud models) or [Ollama](https://ollama.com) (local models, with no data sent out).

It is the desktop version of [IAra-slr](../README.md), derived from [AI LitReview](https://github.com/Deizepe/AI_LitReview), and exchanges data with the [web version](../web/README.md). The desktop app works **with no server and no account**. Each review is a folder on your computer, and you can sync it with the web to review in pairs.

**Download:** installers for Windows (`.exe`, `.msi`) and Linux (`.AppImage`, `.deb`, `.rpm`) on the [Releases](https://github.com/robsonsilvalopes/iara-slr/releases) page. The app tells you when there is a new version.

## Table of contents

- [Review workflow](#review-workflow)
- [Features](#features)
- [Desktop and web](#desktop-and-web)
- [Installation](#installation)
- [Using the app](#using-the-app)
- [Screens](#screens)
- [Prompt templates](#prompt-templates)
- [Syncing with the web](#syncing-with-the-web)
- [Where the data is stored](#where-the-data-is-stored)
- [Development](#structure)
- [Citation](#citation)
- [License](#license)

## Review workflow

IAra-slr follows the established SLR process (planning → execution → reporting). Each review is a **project**, and the project sidebar shows the steps in order, with a ✓ on the finished ones and a summary of what is missing on hover.

| Phase | Steps in the app |
|-------|------------------|
| **Planning** | Project information (protocol), question framework (PICO, PICOC, PCC, SPIDER…), search strings, research questions (RQs), inclusion criteria (ICs), exclusion criteria (ECs), and prompt templates. |
| **Execution** | Studies (import, database search, and PDFs), duplicates, **initial selection** (title and abstract), **final selection** (full text), **data extraction**, and, if enabled in the project, **quality assessment**. |
| **Reporting** | **Report** (protocol, flow numbers, decisions, extractions, and RQ answers), to print or save as PDF or HTML, and **PRISMA 2020** (flow diagram and checklist). |

## Features

| Feature | Description |
|---------|-------------|
| **Local projects** | Each SLR is a `Name.alrproj` folder with the database (SQLite), the PDFs, and the text of the articles. Copying the folder takes the whole project, and there is no server or login. |
| **Planning as a file** | Exports and imports the planning (protocol, framework, strings, RQs, criteria, templates, quality questions) as JSON, **in the same format as the web**. You can also create a new project from a file. |
| **Question framework** | PICO, PICOS/PICOT, PICOC, PCC, SPIDER, PEO, or custom, with keywords and synonyms per element. Drafts search strings for Scopus, IEEE Xplore, PubMed, OpenAlex, and a generic syntax, with date limits. |
| **Study corpus** | Imports spreadsheets (Excel, ODS, CSV) and BibTeX/RIS exports linked to their source database, accepts manual entries, and attaches PDFs in bulk by file name (e.g. `S1.pdf`). |
| **Database search** | Runs the search strings directly on **IEEE Xplore**, **Scopus**, **OpenAlex**, and **PubMed** and adds the results you choose to the project. |
| **Open-access PDFs** | Looks for each study's PDF by DOI in OpenAlex, Europe PMC, Unpaywall, Crossref, CORE, and the DOI page. Accepts only peer-reviewed versions, with no gray literature. |
| **PDF → Markdown** | Converts each PDF to text (Markdown) with PDFium, in the background, so the AI can read the full article (`[[fullstudy]]`). |
| **Duplicates** | Classification of each study and automatic removal of those that repeat the title, DOI, or link of an earlier study. |
| **Initial selection** | As many **human** and **AI** (OpenRouter or Ollama) screenings as you want. Each screening has a fixed model, template, temperature, and reasoning effort, and the AI gives each criterion a 1–7 Likert score with a justification. |
| **Sample calibration** | Optional: the AI only screens the remaining studies after reaching a minimum recall and kappa against human decisions on a random sample (Heller et al., 2026). Borderline cases go to human review. |
| **Final selection** | Full-screen reading with the **PDF** and the **article in Markdown** side by side, keyboard shortcuts, and human and AI screenings over the full text. |
| **Data extraction** | Configurable fields and human and AI extractions answered in JSON. The **passages of the article** the AI took each answer from are highlighted, with one color per field. |
| **Quality assessment** | Optional phase: questions with a code, dimension, and scores. Human or AI assessments, with a total score per study. |
| **Report** | Protocol, flow, decisions, extractions, quality, and RQ answers, to print, save as PDF, or export as HTML. |
| **PRISMA 2020** | Flow diagram computed from the project, with manual adjustments and SVG/PNG export, Sankey diagram, and the 42-item checklist with suggestions from what the project already records and XLSX export. |
| **Transparency** | Tokens (including reasoning), time, and cost in USD of each AI call. XLSX spreadsheets of the screenings and extractions. |
| **Pair review** | By file (export your screening and import the other reviewer's) or by **syncing with the web**. |
| **Task queue** | AI calls, conversions, and downloads run in the background, with limits per provider, retries, cancellation, and resuming when the app reopens. |
| **Keys in the system vault** | API keys (OpenRouter, IEEE, Scopus, NCBI, CORE) are kept in the Windows Credential Manager or GNOME Keyring/KWallet, never in a file. |
| **English and Portuguese** | The interface is in English by default; Portuguese can be chosen in Settings. |

## Desktop and web

| | Desktop | Web |
|--|---------|-----|
| Where it runs | Windows and Linux, offline | Server (Laravel + MySQL) |
| Project | Local `.alrproj` folder | Server database |
| Accounts | None; your reviewer name in Settings | Login and collaborator invitations |
| PDF → Markdown | PDFium (built in) | pymupdf4llm (Python) |
| RQ answers | Written by the researcher in the report | Also by RAG over the included PDFs |
| Pair work | Exchanging files or syncing with the web | Native |

The planning export formats are the same, and "Download from server" brings a project that already exists on the web to the desktop.

## Installation

1. Download the installer for your platform from [Releases](https://github.com/robsonsilvalopes/iara-slr/releases):
   - **Windows 10/11:** `IAra-slr_x.y.z_x64-setup.exe` (recommended) or the `.msi`. The installer is not code-signed yet, so SmartScreen may warn you: click **More info → Run anyway**. WebView2 is installed if missing.
   - **Linux:** `.AppImage` (runs directly and updates itself), `.deb` (Debian/Ubuntu), or `.rpm` (Fedora). Saving API keys requires a password vault (GNOME Keyring or KWallet).
2. Open the app and enter your reviewer name in **Settings**.
3. To use AI: add your **OpenRouter** key or the **Ollama** address (default `http://localhost:11434`) and choose the models in **AI models**.

## Using the app

### 1. Settings and models

- **Settings:** reviewer name and initials, Ollama address, contact e-mail (Unpaywall/Crossref), API keys, language, and web servers to sync with.
- **AI models:** search the OpenRouter list (with price, context, and reasoning effort) or the models installed in Ollama, test a model, and keep the ones the screenings will use.

### 2. Create the project and the protocol

On the home screen, create a project (empty or from a planning file) and choose the folder. In the **planning**, fill in:

- the project information (description, objective, quality assessment and sample calibration on or off);
- the **question framework** and the string drafts it generates;
- the **search strings**, each linked to the database it runs on;
- the **research questions**, **inclusion criteria**, and **exclusion criteria**;
- the **prompt templates** of each phase (the example button gives you a ready structure to adapt).

### 3. Studies and duplicates

- **Studies:** import spreadsheets or BibTeX/RIS choosing the source database, search the databases directly, add studies by hand, attach PDFs (one by one or in bulk), and find open-access PDFs. Each PDF becomes Markdown in the background.
- **Duplicates:** use the automatic removal (repeated title, DOI, or link) and classify the remaining cases.

### 4. Initial selection (title and abstract)

- Create one or more **screenings**: human, or AI with a model, template, temperature, and reasoning effort.
- Run the AI screenings and follow the progress, cost, and tokens.
- Open a study to see the scores and justifications of each screening and record the decision (include, exclude, N/A) with a comment.
- With **sample calibration** on: draw the sample, do the double human screening, test AI configurations, apply the approved one to the remaining studies, and consolidate.
- Download the decisions as XLSX or exchange your screening with another reviewer by file.

### 5. Final selection (full text)

- For the studies included in the initial selection, use screenings whose template has `[[fullstudy]]`.
- In full-screen reading, switch between the **PDF** and the **article** and record the final decision with the criteria.

### 6. Data extraction and quality assessment

- Define the extraction fields (`ED1`, `ED2`…) and run human and AI extractions. In the article, the passages that support each answer are highlighted in the color of the field.
- If quality assessment is on, add the questions (code, dimension, scores) and run human or AI assessments.

### 7. Report and PRISMA 2020

- **Report:** write the answer to each RQ from the included studies. Then print, save as PDF, or export as HTML.
- **PRISMA 2020:** check the flow diagram (adjust boxes for work done outside the tool), download it as SVG/PNG, see the Sankey, and fill in the checklist, which exports to XLSX.

## Screens

| Screen | What it has |
|--------|-------------|
| **Home** | Recent projects, new project (empty or from a file), open folder, and download from server. |
| **Project** | Sidebar with the steps per phase and the state of each one, sync indicator, and the content of the open step. |
| **Studies** | Table (thousands of rows) with a filter by database, import, database search, bulk and open-access PDFs. |
| **Initial and final selection** | List of screenings with progress and cost, study table, and full-screen reading with PDF, article, and AI answers. |
| **Extraction and quality** | Runs, values per study, and the article with the evidence passages highlighted. |
| **Report** | Print-ready document with editable RQ answers. |
| **PRISMA 2020** | Tabs for the diagram (with adjustments), the Sankey, and the checklist. |
| **AI models** | OpenRouter and Ollama catalog, model test, and list of chosen models. |
| **Settings** | Reviewer, AI, databases, keys, language, web server, and update check. |
| **Sync** | Status, sync now, conflicts, history, and project preferences. |

## Prompt templates

Each project has its own templates per phase (initial selection, final selection, extraction, and quality assessment). The variables in `[[ ]]` are replaced with each study's data when the model is called:

| Variable | Use |
|----------|-----|
| `[[id]]` | Study identifier (`S1`, `S2`…) |
| `[[title]]` | Study title |
| `[[abstract]]` | Abstract (initial selection) |
| `[[fullstudy]]` | Full text in Markdown, generated from the PDF (final selection, extraction, quality) |
| `[[inclusioncriteria]]` / `[[exclusioncriteria]]` | Protocol criteria |
| `[[pico]]` | Question framework with the descriptions and keywords of the elements |
| `[[jsondata]]` | Extraction: the JSON to answer (one key per field, plus `_evidence`) and the instructions |
| `[[qualityquestions]]` | Quality: the questions with their scores, the JSON to answer, and the instructions |

AI answers follow a fixed JSON. In the selection, each criterion gets a 1–7 Likert score with a justification; in the extraction, there is one key per field and, in `_evidence`, the passages copied from the article:

```json
{
  "ED1": "2022",
  "ED2": "Journal article",
  "_evidence": {
    "ED1": ["Received 12 January 2022; accepted 3 March 2022"],
    "ED2": []
  }
}
```

## Syncing with the web

To review in pairs with someone who uses the web or another desktop:

1. In **Settings → Web server**, add the server address and connect your account. You sign in through the browser (OAuth), and the token is kept in the system vault.
2. In the project, open the sync screen (at the bottom of the sidebar) and send the project to the server, or, on the home screen, use **Download from server** to bring a project from the web.
3. Syncing can be manual, automatic (every N minutes), or paused, and also runs when the project is closed. PDFs travel by hash, with resumable transfers.
4. When both sides change the same data, the **conflicts** screen shows both versions for you to choose.

Each person uses their own API key, which is never sent to the server. An AI run is only processed where it was created: on this computer or on the web. The API contract is in [sync-api/](../sync-api/README.md).

## Where the data is stored

The folders below keep the original AI LitReview name so that existing installations keep their data.

- **Projects:** wherever you choose, in a `Name.alrproj` folder with `project.db`, `pdfs/`, `markdown/`, and `exports/`.
- **Settings:** `%APPDATA%\AILitReview\config` (Windows) or `~/.config/ailitreview` (Linux).
- **Logs:** `%LOCALAPPDATA%\AILitReview\data\logs` or `~/.local/share/ailitreview/logs`. Change the level with the `ALR_LOG` variable (e.g. `ALR_LOG=debug`).
- **API keys and tokens:** in the system password vault.

Without cloud AI, nothing leaves the computer. With OpenRouter, only the study's title, abstract, or text and the prompt go to the provider.

## Structure

The code is a Rust workspace with a Svelte 5 interface (Tauri 2). The full plan, phase by phase, is in [PLANO_IMPLEMENTACAO.md](PLANO_IMPLEMENTACAO.md) (in Portuguese).

```
crates/
  alr-domain/   types and rules, no IO
  alr-store/    .alrproj folder and SQLite database (migrations in crates/alr-store/migrations)
  alr-config/   settings.json and keys in the system vault
  alr-io/       spreadsheets, BibTeX/RIS, and XLSX exports
  alr-sources/  IEEE, Scopus, OpenAlex, and PubMed search; open-access PDFs by DOI
  alr-pdf/      PDF → Markdown with PDFium
  alr-llm/      OpenRouter and Ollama clients
  alr-jobs/     background task queue (limits, retries, cancel, resume)
  alr-sync/     sync with the web (OAuth PKCE, push/pull, files by hash)
app/
  src-tauri/    Tauri commands (thin layer over the crates)
  ui/           Svelte 5 + TypeScript interface
```

Every domain table has the sync fields (`uuid`, `updated_at`, `updated_by`, `deleted_at`, `server_rev`), and each change is recorded in the `sync_outbox` table to be sent to the web version.

## Development requirements

- Stable Rust (1.94 or newer) with `clippy` and `rustfmt`
- Node.js 22 or newer
- **Windows:** Visual Studio Build Tools with the "Desktop development with C++" workload; WebView2 (included in Windows 11)
- **Linux (Debian/Ubuntu):**
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libssl-dev libdbus-1-dev
  ```
  and a password vault (GNOME Keyring or KWallet) to save API keys.

## Commands

The app needs the PDFium library to compile and to convert PDFs. Download it once (the SHA-256 is checked) to `app/src-tauri/pdfium/`:

```sh
scripts/fetch-pdfium.sh   # on Windows, from Git Bash
```

```sh
cd app
npm install
npm run tauri dev       # app in development mode
npm run tauri build     # installers (NSIS/MSI on Windows; AppImage, deb, and rpm on Linux)

# in desktop/
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

## Versions and updates

The installers come from the [desktop-release.yml](../.github/workflows/desktop-release.yml) workflow, not from development machines:

1. Bump the version in three places: `version` in `Cargo.toml` (workspace), `app/package.json`, and `app/src-tauri/tauri.conf.json`. The workflow refuses the tag if any of them does not match.
2. Commit, create the tag, and push: `git tag desktop-v0.2.0 && git push origin main desktop-v0.2.0`.
3. The workflow builds on Windows and Ubuntu 22.04, downloads PDFium for each platform, and creates a **draft** Release with the installers (NSIS, MSI, AppImage, deb, rpm) and `latest.json`.
4. Test the installers and publish the draft. Only then do installed apps see the new version: the updater reads `releases/latest/download/latest.json` and checks the signature with the public key in `tauri.conf.json`.

The repository must be public for the updater to download `latest.json`. It also needs these secrets in *Settings → Secrets and variables → Actions*:

- `TAURI_SIGNING_PRIVATE_KEY`: the contents of the updater's private key file;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password.

Without the private key you cannot publish updates that installed apps accept. Keep a backup outside your computer. A local `npm run tauri build` also needs these two environment variables, because the build generates the signed updater artifacts.

On Linux, only the AppImage updates itself; `.deb` and `.rpm` are updated by downloading the new package. The Windows installers are not code-signed (Authenticode) yet, so SmartScreen warns on the first installation.

## Citation

IAra-slr is derived from [AI LitReview](https://github.com/Deizepe/AI_LitReview). If you use it in research, please cite the SBES 2026 tool paper:

> Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. *AI LitReview: A Web-Based Tool for AI-Assisted Systematic Literature Reviews.* 40th Brazilian Symposium on Software Engineering (SBES 2026).

## License

MIT, the same as the web version. See [LICENSE](LICENSE). Dependencies with a strong copyleft license (GPL/AGPL) are not accepted; the CI checks this with `cargo-deny` ([deny.toml](deny.toml)).
