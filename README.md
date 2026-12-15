# IARA-SLR

**IARA-SLR** (Intelligent Assistant for Review Automation – Systematic Literature Review) supports **AI-assisted Systematic Literature Reviews (SLRs)**: protocol, study import, duplicate removal, initial and final selection, data extraction, quality assessment, and reporting with PRISMA 2020. It has two versions that work alone or together:

- a **web version**, which a research group installs on its own server;
- a **desktop version**, which each researcher installs on their own computer and can sync with that server.

Language models are optional. They can run **locally**, with [Ollama](https://ollama.com), or in the **cloud**, through [OpenRouter](https://openrouter.ai).

> Derived from [AI LitReview](https://github.com/Deizepe/AI_LitReview), by Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. This is not an official version by the original authors.

## Why two versions

A systematic review is teamwork that takes months, but much of it is done alone: reading abstracts, deciding on full texts, extracting data. IARA-SLR covers both situations.

- **The lab keeps its own data.** The web version runs on a server of the research group, with Docker. Projects, PDFs, and decisions stay in an installation the group controls.
- **Local models on the lab's hardware.** If the server has a GPU, the whole group can use local models through Ollama. The text of the studies does not go to an external provider, and there is no cost per call.
- **Cloud models when they are needed.** With an OpenRouter key, the same project can use hundreds of commercial and open models. Each person uses their own key.
- **Work anywhere.** The desktop version keeps a full copy of the project on the researcher's computer. Reading, deciding, and extracting work without an internet connection, and the changes go to the lab's server at the next sync.

## From the lab to home and back

1. In the lab, the group creates the review on the web version, imports the studies, and invites the collaborators.
2. On their own computer, each person installs the desktop version, connects their account in **Settings → Web server**, and uses **Download from server** to bring the project with its PDFs.
3. At home or on a trip, they continue the analysis on the desktop, even offline: screening, full-text reading, data extraction, and quality assessment.
4. When the server is reachable again, they sync. Their work goes to the server and the work of the rest of the group comes to their computer.
5. If two people changed the same data, the app shows both versions and asks which one to keep. Nothing is overwritten silently.

The opposite path also works: start a review alone on the desktop and, when the group joins, send it to the server.

Syncing can be manual, automatic (every few minutes), or paused. API keys are never sent to the server, and an AI run is processed only where it was created, so nobody pays twice for the same study.

## Testing and comparing models

Each selection, extraction, or quality assessment can have as many runs as you want, human or AI. This makes it possible to study the models themselves, as well as to use them:

- run the same studies with different models, prompts, and temperatures, mixing local (Ollama) and cloud (OpenRouter) models;
- compare the decisions of the models with each other and with those of the reviewers;
- with **sample calibration**, measure recall, precision, and Cohen's kappa against human decisions on a random sample, before letting an AI configuration screen the rest;
- see the tokens, time, and cost of each call, and export the results to spreadsheets.

The people stay in charge: every decision of the AI can be reviewed and changed.

## Which version to use

| | [Web](web/README.md) | [Desktop](desktop/README.md) |
|--|-----|---------|
| **Best for** | Groups and labs | Individual work, at home or on the move |
| **Runs on** | A server, with Docker (Laravel and MySQL) | Windows and Linux (Rust, Tauri, and Svelte) |
| **Access** | Browser, with login and invited collaborators | Installed app, with no server or account needed |
| **Data** | Server database and file storage | One folder per project on the computer |
| **Offline** | No, it needs access to the server | Yes, except cloud models, database searches, and syncing |
| **Local models (Ollama)** | On the server or another machine it can reach | On the computer or another machine it can reach |
| **Cloud models (OpenRouter)** | Yes | Yes |
| **Working together** | Everyone in the same project | Syncing with a server or exchanging files |

Common combinations:

- **Only the desktop:** one person, with no infrastructure.
- **Only the web:** a group that always works connected to the server.
- **Both:** the lab's server as the meeting point and the desktop for each person's daily work.

## Getting started

### On your computer

Download the installer from [Releases](https://github.com/robsonsilvalopes/iara-slr/releases) and follow the [desktop guide](desktop/README.md#installation). If no installer is listed there yet, you can [build the app](desktop/README.md#development-requirements) from this repository.

### On a lab server

1. Follow the [Docker installation](web/README.md#installation-with-docker-recommended). For production, see also [Coolify](web/README.md#production-deployment-coolify).
2. To offer local models, start the optional Ollama service, with or without a GPU.
3. To let the desktop version sync, which is **off by default**:
   - give the server an **HTTPS** address (the desktop refuses plain HTTP, except on `localhost`);
   - set `SYNC_API_ENABLED=true` in `web/.env`;
   - in the app container, run these commands once:

     ```sh
     php artisan passport:keys         # keys that sign the access tokens
     php artisan sync:oauth-client     # registers the desktop app
     ```

   On Coolify, the keys go in variables instead, and the client is registered on each deploy: see [Coolify](web/README.md#production-deployment-coolify).

4. Researchers who work from home need to reach that address, for example through the institution's VPN. If it is only available inside the lab, they can work offline and sync when they are back.

### To develop

In VS Code, open `iara-slr.code-workspace`, which shows the three folders in one window.

## What is in this repository

| Folder | Contents |
|--------|----------|
| [web/](web/README.md) | Collaborative web app |
| [desktop/](desktop/README.md) | App for Windows and Linux |
| [sync-api/](sync-api/README.md) | Contract for syncing the two: OpenAPI, JSON Schemas, and examples |

The web and desktop apps test their data against the same contract. A change in `sync-api/` runs the CI of both.

## Citation

If you use it in research, please cite the paper of the original tool:

> Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. *AI LitReview: A Web-Based Tool for AI-Assisted Systematic Literature Reviews.* 40th Brazilian Symposium on Software Engineering (SBES 2026).

## License

[MIT](LICENSE), keeping the copyright of the original authors.
