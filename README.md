# IAra-slr

O **IAra-slr** apoia **revisões sistemáticas da literatura (RSL) assistidas por IA**: protocolo, importação de estudos, remoção de duplicados, seleção inicial e final, extração de dados, avaliação de qualidade e relatório. Os modelos de linguagem são opcionais e vêm do [OpenRouter](https://openrouter.ai) ou do [Ollama](https://ollama.com).

> Projeto derivado do [AI LitReview](https://github.com/Deizepe/AI_LitReview), de Anderson Deizepe, Katia Romero Felizardo e Roberto Pereira. Não é uma versão oficial dos autores originais.

## O que há neste repositório

| Pasta | Conteúdo |
|-------|----------|
| [web/](web/README.md) | Aplicação web colaborativa (Laravel e MySQL) |
| [desktop/](desktop/README.md) | Aplicativo para Windows e Linux (Rust, Tauri e Svelte), que funciona sem servidor e sem conta |
| [sync-api/](sync-api/README.md) | Contrato da sincronização entre os dois: OpenAPI, JSON Schemas e exemplos |

A web e o desktop testam seus dados contra o mesmo contrato. Uma mudança em `sync-api/` roda o CI dos dois.

## Como começar

- **Usar no computador:** baixe o instalador em [Releases](https://github.com/robsonsilvalopes/iara-slr/releases) e siga o [guia do desktop](desktop/README.md#instalação).
- **Subir a versão web:** siga a [instalação com Docker](web/README.md#installation-with-docker-recommended).
- **Desenvolver:** no VS Code, abra `iara-slr.code-workspace`, que reúne as três pastas numa janela.

## Citação

Se usar em pesquisa, cite o artigo da ferramenta original:

> Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. *AI LitReview: A Web-Based Tool for AI-Assisted Systematic Literature Reviews.* 40th Brazilian Symposium on Software Engineering (SBES 2026).

## Licença

[MIT](LICENSE), com o copyright dos autores originais mantido.
