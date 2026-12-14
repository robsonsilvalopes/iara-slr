# IAra-slr Desktop

O **IAra-slr Desktop** é um aplicativo para Windows e Linux que apoia **revisões sistemáticas da literatura (RSL) assistidas por IA**, em Engenharia de Software e áreas afins. Ele cobre o processo inteiro: **protocolo**, **importação e busca de estudos**, **remoção de duplicados**, **seleção inicial e final**, **extração de dados**, **avaliação de qualidade** e **relatório com PRISMA 2020**. Os modelos de linguagem (LLMs) são opcionais e vêm do [OpenRouter](https://openrouter.ai) (centenas de modelos na nuvem) ou do [Ollama](https://ollama.com) (modelos locais, sem enviar dados para fora).

É a versão desktop do [IAra-slr](../README.md), derivado do [AI LitReview](https://github.com/Deizepe/AI_LitReview), e troca dados com a [versão web](../web/README.md). O desktop funciona **sem servidor e sem conta**. Cada revisão fica numa pasta do seu computador, e dá para sincronizar com a web para revisar em dupla.

**Download:** instaladores para Windows (`.exe`, `.msi`) e Linux (`.AppImage`, `.deb`, `.rpm`) na página de [Releases](https://github.com/robsonsilvalopes/iara-slr/releases). O app avisa quando sai uma versão nova.

## Sumário

- [Fluxo da revisão](#fluxo-da-revisão)
- [Funcionalidades](#funcionalidades)
- [Desktop e web](#desktop-e-web)
- [Instalação](#instalação)
- [Usando o aplicativo](#usando-o-aplicativo)
- [Telas](#telas)
- [Templates de prompt](#templates-de-prompt)
- [Sincronização com a web](#sincronização-com-a-web)
- [Onde ficam os dados](#onde-ficam-os-dados)
- [Desenvolvimento](#estrutura)
- [Citação](#citação)
- [Licença](#licença)

## Fluxo da revisão

O IAra-slr segue o processo clássico de RSL (planejamento → condução → relato). Cada revisão é um **projeto**, e a barra lateral do projeto mostra as etapas na ordem, com ✓ nas que estão concluídas e um resumo do que falta ao passar o mouse.

| Fase | Etapas no aplicativo |
|------|----------------------|
| **Planejamento** | Informações do projeto (protocolo), framework de perguntas (PICO, PICOC, PCC, SPIDER…), strings de busca, perguntas de pesquisa (RQs), critérios de inclusão (ICs) e de exclusão (ECs) e templates de prompt. |
| **Condução** | Estudos (importação, busca nas bases e PDFs), duplicados, **seleção inicial** (título e resumo), **seleção final** (texto completo), **extração de dados** e, se ligada no projeto, **avaliação de qualidade**. |
| **Relato** | **Relatório** (protocolo, números do fluxo, decisões, extrações e respostas das RQs), para imprimir, salvar em PDF ou HTML, e **PRISMA 2020** (diagrama de fluxo e checklist). |

## Funcionalidades

| Funcionalidade | Descrição |
|----------------|-----------|
| **Projetos locais** | Cada RSL é uma pasta `Nome.alrproj` com o banco (SQLite), os PDFs e o texto dos artigos. Copiar a pasta leva o projeto inteiro, e não há servidor nem login. |
| **Planejamento em arquivo** | Exporta e importa o planejamento (protocolo, framework, strings, RQs, critérios, templates, questões de qualidade) em JSON, **no mesmo formato da web**. Também dá para criar um projeto novo a partir de um arquivo. |
| **Framework de perguntas** | PICO, PICOS/PICOT, PICOC, PCC, SPIDER, PEO ou personalizado, com palavras-chave e sinônimos por elemento. Gera rascunhos de string para Scopus, IEEE Xplore, PubMed, OpenAlex e genérico, com limite de datas. |
| **Corpus de estudos** | Importa planilhas (Excel, ODS, CSV) e exportações BibTeX/RIS ligadas à base de origem, aceita cadastro manual e associa PDFs em lote pelo nome do arquivo (ex.: `S1.pdf`). |
| **Busca nas bases** | Roda as strings de busca direto no **IEEE Xplore**, **Scopus**, **OpenAlex** e **PubMed** e adiciona os resultados escolhidos ao projeto. |
| **PDFs de acesso aberto** | Procura o PDF de cada estudo pelo DOI em OpenAlex, Europe PMC, Unpaywall, Crossref, CORE e na página do DOI. Aceita só versões revisadas por pares, sem literatura cinzenta. |
| **PDF → Markdown** | Converte cada PDF em texto (Markdown) com o PDFium, em segundo plano, para a IA ler o artigo completo (`[[fullstudy]]`). |
| **Duplicados** | Classificação de cada estudo e remoção automática de quem repete o título, o DOI ou o link de um estudo anterior. |
| **Seleção inicial** | Triagens **humanas** e **por IA** (OpenRouter ou Ollama), quantas quiser. Cada triagem tem modelo, template, temperatura e esforço de raciocínio fixos, e a IA dá uma nota Likert de 1 a 7 por critério, com justificativa. |
| **Calibração por amostra** | Opcional: a IA só tria o restante depois de atingir recall e kappa mínimos contra decisões humanas numa amostra sorteada (Heller et al., 2026). Os casos duvidosos vão para revisão humana. |
| **Seleção final** | Leitura em tela cheia com o **PDF** e o **artigo em Markdown** lado a lado, atalhos de teclado e triagens humanas e por IA sobre o texto completo. |
| **Extração de dados** | Campos configuráveis e extrações humanas e por IA com resposta em JSON. Os **trechos do artigo** de onde a IA tirou cada resposta ficam destacados, numa cor por campo. |
| **Avaliação de qualidade** | Fase opcional: questões com código, dimensão e notas. Avaliações humanas ou por IA, com nota total por estudo. |
| **Relatório** | Protocolo, fluxo, decisões, extrações, qualidade e respostas das RQs, para imprimir, salvar em PDF ou exportar em HTML. |
| **PRISMA 2020** | Diagrama de fluxo calculado do projeto, com ajustes manuais e exportação SVG/PNG, diagrama Sankey e checklist dos 42 itens com sugestões do que o projeto já registra e exportação XLSX. |
| **Transparência** | Tokens (inclusive de raciocínio), tempo e custo em USD de cada chamada à IA. Planilhas XLSX das triagens e extrações. |
| **Revisão em dupla** | Por arquivo (exporte sua triagem e importe a do outro revisor) ou pela **sincronização com a web**. |
| **Fila de tarefas** | As chamadas à IA, conversões e downloads rodam em segundo plano, com limites por provedor, novas tentativas, cancelamento e retomada ao reabrir o app. |
| **Chaves no cofre do sistema** | As chaves de API (OpenRouter, IEEE, Scopus, NCBI, CORE) ficam no Gerenciador de Credenciais do Windows ou no GNOME Keyring/KWallet, nunca em arquivo. |
| **Português e inglês** | A interface segue o idioma do sistema e pode ser trocada nas Configurações. |

## Desktop e web

| | Desktop | Web |
|--|---------|-----|
| Onde roda | Windows e Linux, offline | Servidor (Laravel + MySQL) |
| Projeto | Pasta local `.alrproj` | Banco do servidor |
| Contas | Nenhuma; seu nome de revisor nas Configurações | Login e convite de colaboradores |
| PDF → Markdown | PDFium (embutido) | pymupdf4llm (Python) |
| Respostas das RQs | Escritas pelo pesquisador no relatório | Também por RAG sobre os PDFs incluídos |
| Trabalho em dupla | Troca de arquivos ou sincronização com a web | Nativo |

Os formatos de exportação do planejamento são os mesmos, e "Baixar do servidor" traz para o desktop um projeto que já existe na web.

## Instalação

1. Baixe o instalador da sua plataforma em [Releases](https://github.com/robsonsilvalopes/iara-slr/releases):
   - **Windows 10/11:** `IAra-slr_x.y.z_x64-setup.exe` (recomendado) ou o `.msi`. O instalador ainda não tem assinatura de código, então o SmartScreen pode avisar: clique em **Mais informações → Executar assim mesmo**. O WebView2 é instalado se faltar.
   - **Linux:** `.AppImage` (roda direto e se atualiza sozinho), `.deb` (Debian/Ubuntu) ou `.rpm` (Fedora). Para salvar chaves de API, é preciso um cofre de senhas (GNOME Keyring ou KWallet).
2. Abra o app e, em **Configurações**, informe seu nome de revisor.
3. Para usar IA: cadastre a chave do **OpenRouter** ou o endereço do **Ollama** (padrão `http://localhost:11434`) e escolha os modelos em **Modelos de IA**.

## Usando o aplicativo

### 1. Configurações e modelos

- **Configurações:** nome e iniciais do revisor, endereço do Ollama, e-mail de contato (Unpaywall/Crossref), chaves de API, idioma e servidores web para sincronizar.
- **Modelos de IA:** busque na lista do OpenRouter (com preço, contexto e esforço de raciocínio) ou nos modelos instalados no Ollama, teste o modelo e guarde os que as triagens vão usar.

### 2. Criar o projeto e o protocolo

Na tela inicial, crie um projeto (vazio ou a partir de um arquivo de planejamento) e escolha a pasta. No **planejamento**, preencha:

- informações do projeto (descrição, objetivo, avaliação de qualidade e calibração por amostra ligadas ou não);
- o **framework de perguntas** e os rascunhos de string que ele gera;
- **strings de busca**, cada uma ligada à base onde roda;
- **perguntas de pesquisa**, **critérios de inclusão** e **de exclusão**;
- **templates de prompt** de cada fase (o botão de exemplo traz uma estrutura pronta para adaptar).

### 3. Estudos e duplicados

- **Estudos:** importe planilhas ou BibTeX/RIS escolhendo a base de origem, busque direto nas bases, cadastre à mão, anexe PDFs (um a um ou em lote) e procure PDFs de acesso aberto. Cada PDF vira Markdown em segundo plano.
- **Duplicados:** use a remoção automática (título, DOI ou link repetidos) e classifique os casos restantes.

### 4. Seleção inicial (título e resumo)

- Crie uma ou mais **triagens**: humana, ou por IA com modelo, template, temperatura e esforço de raciocínio.
- Rode as triagens por IA e acompanhe o progresso, o custo e os tokens.
- Abra um estudo para ver as notas e justificativas de cada triagem e registre a decisão (incluir, excluir, N/A) com comentário.
- Com a **calibração por amostra** ligada: sorteie a amostra, faça a dupla triagem humana, teste configurações de IA, aplique a aprovada ao restante e consolide.
- Baixe as decisões em XLSX ou troque a sua triagem com outro revisor por arquivo.

### 5. Seleção final (texto completo)

- Para os estudos incluídos na seleção inicial, use triagens cujo template tem `[[fullstudy]]`.
- Na leitura em tela cheia, alterne entre o **PDF** e o **artigo** e registre a decisão final com os critérios.

### 6. Extração de dados e avaliação de qualidade

- Defina os campos de extração (`ED1`, `ED2`…) e rode extrações humanas e por IA. No artigo, os trechos que sustentam cada resposta aparecem destacados na cor do campo.
- Se a avaliação de qualidade estiver ligada, cadastre as questões (código, dimensão, notas) e rode avaliações humanas ou por IA.

### 7. Relatório e PRISMA 2020

- **Relatório:** escreva a resposta de cada RQ a partir dos estudos incluídos. Depois imprima, salve em PDF ou exporte em HTML.
- **PRISMA 2020:** confira o diagrama de fluxo (ajuste caixas feitas fora da ferramenta), baixe em SVG/PNG, veja o Sankey e preencha o checklist, que sai em XLSX.

## Telas

| Tela | O que tem |
|------|-----------|
| **Início** | Projetos recentes, novo projeto (vazio ou de arquivo), abrir pasta e baixar do servidor. |
| **Projeto** | Barra lateral com as etapas por fase e o estado de cada uma, indicador de sincronização e o conteúdo da etapa aberta. |
| **Estudos** | Tabela (milhares de linhas) com filtro por base, importação, busca nas bases, PDFs em lote e de acesso aberto. |
| **Seleção inicial e final** | Lista de triagens com progresso e custo, tabela de estudos e leitura em tela cheia com PDF, artigo e respostas da IA. |
| **Extração e qualidade** | Execuções, valores por estudo e o artigo com os trechos de evidência destacados. |
| **Relatório** | Documento pronto para impressão, com as respostas das RQs editáveis. |
| **PRISMA 2020** | Abas do diagrama (com ajustes), do Sankey e do checklist. |
| **Modelos de IA** | Catálogo do OpenRouter e do Ollama, teste de modelo e lista de modelos escolhidos. |
| **Configurações** | Revisor, IA, bases, chaves, idioma, servidor web e a verificação de atualizações. |
| **Sincronização** | Estado, sincronizar agora, conflitos, histórico e preferências do projeto. |

## Templates de prompt

Cada projeto tem os próprios templates, por fase (seleção inicial, seleção final, extração e avaliação de qualidade). As variáveis entre `[[ ]]` são trocadas pelos dados de cada estudo na hora da chamada:

| Variável | Uso |
|----------|-----|
| `[[id]]` | Identificador do estudo (`S1`, `S2`…) |
| `[[title]]` | Título do estudo |
| `[[abstract]]` | Resumo (seleção inicial) |
| `[[fullstudy]]` | Texto completo em Markdown, gerado do PDF (seleção final, extração, qualidade) |
| `[[inclusioncriteria]]` / `[[exclusioncriteria]]` | Critérios do protocolo |
| `[[pico]]` | Framework de perguntas com as descrições e palavras-chave dos elementos |
| `[[jsondata]]` | Extração: o JSON a responder (uma chave por campo, mais `_evidence`) e as instruções |
| `[[qualityquestions]]` | Qualidade: as questões com as notas, o JSON a responder e as instruções |

As respostas da IA seguem um JSON fixo. Na seleção, cada critério recebe uma nota Likert de 1 a 7 com justificativa; na extração, há uma chave por campo e, em `_evidence`, os trechos copiados do artigo:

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

## Sincronização com a web

Para revisar em dupla com quem usa a web ou outro desktop:

1. Em **Configurações → Servidor web**, adicione o endereço do servidor e clique em **Conectar conta**. O login é feito no navegador (OAuth), e o token fica no cofre do sistema.
2. No projeto, abra **Sincronização** (no rodapé da barra lateral) e clique em **Enviar para o servidor**, ou, na tela inicial, use **Baixar do servidor** para trazer um projeto da web.
3. A sincronização pode ser manual, automática (a cada N minutos) ou pausada, e roda também ao fechar o projeto. Os PDFs vão e voltam por hash, com transferência retomável.
4. Quando os dois lados alteram o mesmo dado, a tela de **conflitos** mostra as duas versões para você escolher.

Cada pessoa usa a própria chave de API, que nunca é enviada ao servidor. Uma execução por IA só roda onde foi criada: neste computador ou na web. O contrato da API está em [sync-api/](../sync-api/README.md).

## Onde ficam os dados

- **Projetos:** onde você escolher, numa pasta `Nome.alrproj` com `project.db`, `pdfs/`, `markdown/` e `exports/`.
- **Configurações:** `%APPDATA%\AILitReview\config` (Windows) ou `~/.config/ailitreview` (Linux).
- **Logs:** `%LOCALAPPDATA%\AILitReview\data\logs` ou `~/.local/share/ailitreview/logs`. O nível muda com a variável `ALR_LOG` (ex.: `ALR_LOG=debug`).
- **Chaves de API e tokens:** no cofre de senhas do sistema.

Sem IA na nuvem, nada sai do computador. Com o OpenRouter, vão para o provedor só o título, o resumo ou o texto do estudo e o prompt.

## Estrutura

O código é um workspace Rust com a interface em Svelte 5 (Tauri 2). O plano completo, fase a fase, está em [PLANO_IMPLEMENTACAO.md](PLANO_IMPLEMENTACAO.md).

```
crates/
  alr-domain/   tipos e regras, sem IO
  alr-store/    pasta .alrproj e banco SQLite (migrations em crates/alr-store/migrations)
  alr-config/   settings.json e chaves no cofre do sistema
  alr-sources/  busca em IEEE, Scopus, OpenAlex e PubMed; PDFs de acesso aberto pelo DOI
  alr-pdf/      PDF → Markdown com o PDFium
  alr-llm/      clientes do OpenRouter e do Ollama
  alr-jobs/     fila de tarefas em segundo plano (limites, novas tentativas, cancelar, retomar)
  alr-sync/     sincronização com a web (OAuth PKCE, push/pull, arquivos por hash)
app/
  src-tauri/    comandos Tauri (camada fina sobre os crates)
  ui/           interface Svelte 5 + TypeScript
```

Um projeto é uma pasta `Nome.alrproj` com `project.db`, `pdfs/`, `markdown/` e `exports/`. Copiar a pasta leva o projeto inteiro. Toda tabela de domínio já tem os campos de sincronização (`uuid`, `updated_at`, `updated_by`, `deleted_at`, `server_rev`) e cada alteração entra na tabela `sync_outbox`, para a sincronização com a versão web (Fase 8).

## Requisitos de desenvolvimento

- Rust estável (1.94 ou mais novo) com `clippy` e `rustfmt`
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

# em desktop/
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

## Versões e atualizações

Os instaladores saem do workflow [desktop-release.yml](../.github/workflows/desktop-release.yml), não de máquinas de
desenvolvimento:

1. Suba a versão nos três lugares: `version` em `Cargo.toml` (workspace), `app/package.json` e
   `app/src-tauri/tauri.conf.json`. O workflow recusa a tag se algum não bater.
2. Faça o commit, crie a tag e envie: `git tag desktop-v0.2.0 && git push origin main desktop-v0.2.0`.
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

## Citação

O IAra-slr é derivado do [AI LitReview](https://github.com/Deizepe/AI_LitReview). Se usar em pesquisa, cite o artigo da ferramenta no SBES 2026:

> Anderson Deizepe, Katia Romero Felizardo, and Roberto Pereira. *AI LitReview: A Web-Based Tool for AI-Assisted Systematic Literature Reviews.* 40th Brazilian Symposium on Software Engineering (SBES 2026).

## Licença

MIT, a mesma da versão web. Veja [LICENSE](LICENSE). Dependências com licença copyleft forte (GPL/AGPL) não são aceitas; o CI verifica com `cargo-deny` ([deny.toml](deny.toml)).
