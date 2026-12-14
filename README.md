# AI LitReview Desktop

Versão desktop (Windows e Linux) do [AI LitReview](https://github.com/robsonsilvalopes/AI_LitReview), em Rust com Tauri 2 e Svelte 5. O plano completo está em [PLANO_IMPLEMENTACAO.md](PLANO_IMPLEMENTACAO.md).

**Estado:** Fases 0 a 7 prontas (projetos, configurações, corpus de estudos, busca nas bases, PDF → Markdown, modelos de IA e fila de tarefas, seleção inicial com triagens humanas e por IA e calibração por amostra, seleção final com o texto completo, leitor de PDF e busca de PDFs de acesso aberto, extração de dados e avaliação de qualidade com os trechos da IA destacados no artigo, relatório para impressão ou HTML, diagrama PRISMA 2020 com ajustes e exportação SVG/PNG, checklist PRISMA com XLSX e Sankey). As demais etapas aparecem no menu, desabilitadas, com a fase em que chegam.

## Estrutura

```
crates/
  alr-domain/   tipos e regras, sem IO
  alr-store/    pasta .alrproj e banco SQLite (migrations em crates/alr-store/migrations)
  alr-config/   settings.json e chaves no cofre do sistema
  alr-sources/  busca em IEEE, Scopus, OpenAlex e PubMed; PDFs de acesso aberto pelo DOI
  alr-pdf/      PDF → Markdown com o PDFium
  alr-llm/      clientes do OpenRouter e do Ollama
  alr-jobs/     fila de tarefas em segundo plano (limites, novas tentativas, cancelar, retomar)
app/
  src-tauri/    comandos Tauri (camada fina sobre os crates)
  ui/           interface Svelte 5 + TypeScript
```

Um projeto é uma pasta `Nome.alrproj` com `project.db`, `pdfs/`, `markdown/` e `exports/`. Copiar a pasta leva o projeto inteiro. Toda tabela de domínio já tem os campos de sincronização (`uuid`, `updated_at`, `updated_by`, `deleted_at`, `server_rev`) e cada alteração entra na tabela `sync_outbox`, para a sincronização com a versão web (Fase 8).

Configurações ficam em `%APPDATA%\AILitReview\config` (Windows) ou `~/.config/ailitreview` (Linux). Logs em `%LOCALAPPDATA%\AILitReview\data\logs` ou `~/.local/share/ailitreview/logs`; o nível muda com a variável `ALR_LOG` (ex.: `ALR_LOG=debug`).

## Requisitos de desenvolvimento

- Rust estável (1.89 ou mais novo) com `clippy` e `rustfmt`
- Node.js 22 ou mais novo
- **Windows:** Visual Studio Build Tools com o workload "Desenvolvimento para desktop com C++"; WebView2 (já vem no Windows 11)
- **Linux (Debian/Ubuntu):**
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libssl-dev libdbus-1-dev
  ```
  e um cofre de senhas (GNOME Keyring ou KWallet) para salvar chaves de API.

## Comandos

A conversão de PDF usa a biblioteca do PDFium, baixada uma vez (com SHA-256 conferido) para `app/src-tauri/pdfium/`:

```sh
scripts/fetch-pdfium.sh   # no Windows, pelo Git Bash
```

```sh
cd app
npm install
npm run tauri dev       # app em modo de desenvolvimento
npm run tauri build     # instaladores (NSIS/MSI no Windows; AppImage, deb e rpm no Linux)

# na raiz
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

## Versões e atualizações

Os instaladores saem do workflow [release.yml](.github/workflows/release.yml), não de máquinas de
desenvolvimento:

1. Suba a versão nos três lugares: `version` em `Cargo.toml` (workspace), `app/package.json` e
   `app/src-tauri/tauri.conf.json`. O workflow recusa a tag se algum não bater.
2. Faça o commit, crie a tag e envie: `git tag v0.2.0 && git push origin main v0.2.0`.
3. O workflow compila no Windows e no Ubuntu 22.04, baixa o PDFium de cada plataforma e cria uma
   Release **em rascunho** com os instaladores (NSIS, MSI, AppImage, deb, rpm) e o `latest.json`.
4. Teste os instaladores e publique o rascunho. Só então os apps instalados veem a versão nova:
   o updater lê `releases/latest/download/latest.json` e confere a assinatura com a chave
   pública em `tauri.conf.json`.

O repositório precisa ser público para o updater baixar o `latest.json`. Ele também precisa destes
secrets em *Settings → Secrets and variables → Actions*:

- `TAURI_SIGNING_PRIVATE_KEY`: o conteúdo do arquivo da chave privada do updater;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: a senha dela.

Sem a chave privada não dá para publicar atualizações que os apps já instalados aceitem. Guarde um
backup fora do computador. Um `npm run tauri build` local também precisa dessas duas variáveis de
ambiente, porque o build gera os artefatos assinados do updater.

No Linux, só o AppImage se atualiza sozinho; `.deb` e `.rpm` são atualizados baixando o pacote
novo. Os instaladores do Windows ainda não têm assinatura de código (Authenticode), então o
SmartScreen avisa na primeira instalação.

## Licença

MIT, a mesma da versão web. Veja [LICENSE](LICENSE). Dependências com licença copyleft forte (GPL/AGPL) não são aceitas; o CI verifica com `cargo-deny` ([deny.toml](deny.toml)).
