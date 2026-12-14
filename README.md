# IAra-slr

**IAra-slr** supports **AI-assisted Systematic Literature Reviews (SLRs)**: protocol, study import, duplicate removal, initial and final selection, data extraction, quality assessment, and reporting. Language models are optional and come from [OpenRouter](https://openrouter.ai) or [Ollama](https://ollama.com).

> Derived from [AI LitReview](https://github.com/Deizepe/AI_LitReview), by Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. This is not an official version by the original authors.

## What is in this repository

| Folder | Contents |
|--------|----------|
| [web/](web/README.md) | Collaborative web app (Laravel and MySQL) |
| [desktop/](desktop/README.md) | App for Windows and Linux (Rust, Tauri, and Svelte) that works with no server and no account |
| [sync-api/](sync-api/README.md) | Contract for syncing the two: OpenAPI, JSON Schemas, and examples |

The web and desktop apps test their data against the same contract. A change in `sync-api/` runs the CI of both.

## Getting started

- **Use it on your computer:** download the installer from [Releases](https://github.com/robsonsilvalopes/iara-slr/releases) and follow the [desktop guide](desktop/README.md#installation).
- **Run the web version:** follow the [Docker installation](web/README.md#installation-with-docker-recommended).
- **Develop:** in VS Code, open `iara-slr.code-workspace`, which shows the three folders in one window.

## Citation

If you use it in research, please cite the paper of the original tool:

> Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. *AI LitReview: A Web-Based Tool for AI-Assisted Systematic Literature Reviews.* 40th Brazilian Symposium on Software Engineering (SBES 2026).

## License

[MIT](LICENSE), keeping the copyright of the original authors.
