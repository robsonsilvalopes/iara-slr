# AI LitReview Desktop: plano de implementação em Rust (Windows e Linux)

Base analisada: `robsonsilvalopes/AI_LitReview` (Laravel 12, MySQL, fila `database`, S3, Blade + Materio/Bootstrap, ApexCharts, DataTables, marked, d3).

## 1. O que existe hoje

| Área | Onde está no Laravel | Tamanho aprox. |
|---|---|---|
| Protocolo (RQs, ICs, ECs, strings de busca, framework PICO/PICOC/PCC/SPIDER...) | `ResearchQuestion/Inclusion/Exclusion/SearchString Controller`, `Services/QuestionFramework.php` | ~950 linhas |
| Corpus de estudos (Excel/CSV, BibTeX/RIS, manual, upload em lote de PDFs, duplicados) | `StudyController.php` (2.786 linhas), `Services/BibliographyParser.php` | ~3.200 |
| Busca em bases (IEEE Xplore, Scopus, OpenAlex, PubMed) | `Services/DatabaseSearch.php`, `DatabaseSearchController.php` | ~580 |
| PDFs de acesso aberto (OpenAlex, Europe PMC, Unpaywall, Crossref, CORE, `citation_pdf_url`) | `Services/OpenAccessPdf.php`, `Jobs/DownloadStudyPdf.php` | ~520 |
| PDF → Markdown | `scripts/pdf_to_markdown.py` (pymupdf4llm), `Jobs/GenerateStudyMarkdown.php`, `Services/StudyMarkdown.php` | pequeno, mas é dependência Python |
| Seleção inicial e final (Humana, OpenRouter, Ollama, escala Likert, esforço de raciocínio) | `Initial/FinalScreeningController`, 8 jobs `Process*`, `AiScreeningCriteria.php`, `ReasoningEffort.php` | ~4.000 |
| Calibração por amostra (recall, kappa, bootstrap IC 95%, semente Mt19937) | `Services/SampleCalibration.php`, `InitialCalibrationController.php` | ~1.100 |
| Extração de dados com evidências destacadas | `ExtractionController`, jobs `ProcessExtraction*`, `ExtractionEvidence.php` | ~1.400 |
| Avaliação de qualidade | `QualityAssessment*`, `QualityQuestion*`, `QualityAssessmentAi.php`, `QualityReport.php` | ~800 |
| Templates de prompt com variáveis `[[...]]` | `TemplateController`, `TemplateExamples.php` | ~350 |
| Relatório, PRISMA 2020 (fluxo SVG/PNG e checklist de 42 itens), Sankey | `PrismaFlow.php`, `PrismaChecklist.php`, `PrismaController`, views `report*` | ~1.000 + views |
| Exportação XLS por fase, import/export JSON do planejamento | PhpSpreadsheet em 6 controllers, `ProjectImporter.php` | ~600 |
| Etapas da revisão e estatísticas | `ProjectSteps.php`, `ProjectStatistics.php` | ~300 |

Cerca de 16,5 mil linhas de PHP de domínio (sem contar views Blade e o template Materio) e 67 migrations (~39 tabelas, das quais algumas são infraestrutura do Laravel: `cache`, `jobs`, `sessions`, Pulse).

Observação: o README cita "RAG-based report generation", mas no código a resposta de cada RQ é um campo de texto (`research_questions.answer`) preenchido pelo usuário. Não há embeddings nem recuperação. O plano trata RAG como funcionalidade nova e opcional (Fase 9b).

## 2. O que muda ao virar desktop

| Web hoje | Desktop |
|---|---|
| Multiusuário, login, colaboradores por e-mail, papéis | Um usuário local por instalação, sem login para usar o app. Um "perfil de revisor" (nome, iniciais) grava quem decidiu. Ao conectar a um servidor web, o perfil passa a ser a conta da web, e os papéis (dono, colaborador) vêm do servidor. |
| MySQL | SQLite (um arquivo por projeto, ver 3.3) |
| S3 / disco local | Pasta do projeto no disco |
| Fila `database` + 2 workers | Executor de tarefas assíncrono dentro do app (tokio), com fila persistida no SQLite para retomar após fechar o app |
| Chaves de API criptografadas na tabela `users` | Cofre do sistema operacional (Windows Credential Manager, Secret Service no Linux) |
| Python + pymupdf4llm no servidor | Conversão em Rust, sem Python (ver 3.5) |
| Pulse, Docker, Coolify, páginas de demonstração do Materio | Removidos |

### Trabalho em dupla

A revisão sistemática pede dupla triagem, e a calibração por amostra exige **duas triagens humanas** para calcular o kappa. Há dois caminhos:

- **Principal: sincronização com a versão web** (seção 3.7). O projeto fica no servidor; cada revisor trabalha no desktop (off-line, se quiser) ou na web, e as triagens de todos se encontram no servidor. Kappa, divergências e consolidação usam os dados do servidor.
- **Alternativo, sem servidor:** cada revisor exporta suas triagens num arquivo `.alr-screening.json` (decisões, comentários, revisor, data); o dono importa e ele aparece como mais uma triagem "Humana – Revisor B". Serve para quem não usa a versão web.

A sincronização exige trabalho também na versão web (API de sincronização, seção 3.7.6), feito depois. O desktop precisa nascer preparado para ela: identificadores globais, controle de alterações e lápides no esquema desde a Fase 0.

## 3. Arquitetura

### 3.1 Stack

| Camada | Escolha | Por quê |
|---|---|---|
| Shell desktop | **Tauri 2** | Binário pequeno, Windows (WebView2) e Linux (WebKitGTK), instaladores prontos, atualizador assinado. Permite reaproveitar a lógica de interface que já é HTML/JS (marked, ApexCharts, tabelas). |
| Interface | **Svelte 5 + TypeScript + Vite** (decidido), Bootstrap 5 ou Tailwind | Leve, sem runtime pesado. |
| Banco | **SQLite via `sqlx`** (migrations embutidas, queries verificadas em compilação) | Arquivo único, transações, FTS5 para busca textual. |
| HTTP | `reqwest` (rustls) + `tokio` | OpenRouter, Ollama, APIs bibliográficas, PDFs. |
| JSON / validação | `serde`, `serde_json`, `schemars` | Esquemas de resposta das IAs. |
| XLSX | `rust_xlsxwriter` (escrita), `calamine` (leitura de Excel/CSV), `csv` | Substitui PhpSpreadsheet. |
| PDF → texto | `pdfium-render` (PDFium, licença BSD/Apache) | Ver 3.5. |
| Visualização de PDF | **pdf.js** no frontend | O WebKitGTK do Linux não exibe PDF embutido; o pdf.js funciona igual nos dois sistemas. |
| Markdown | `marked` no frontend (já usado), `pulldown-cmark` no Rust quando precisar | |
| Gráficos | ApexCharts (já usado), d3-sankey para o fluxo | Reaproveita o que existe. |
| Segredos | crate `keyring` | Fallback: arquivo cifrado com `age`/senha quando não há Secret Service (alguns ambientes Linux). |
| Logs | `tracing` + arquivo rotativo no diretório de dados | |
| Aleatoriedade reprodutível | `rand_mt` (Mt19937) | Ver 3.6. |

### 3.2 Workspace Cargo

```
ai_litreview_desktop/
├── Cargo.toml                  (workspace)
├── crates/
│   ├── alr-domain/     tipos, regras, montagem de prompt, parsing de respostas,
│   │                   métricas (kappa, recall, bootstrap), PRISMA, etapas — sem IO
│   ├── alr-store/      SQLite: migrations, repositórios, fila de tarefas
│   ├── alr-llm/        clientes OpenRouter e Ollama, catálogo de modelos, custo/tokens
│   ├── alr-sources/    IEEE, Scopus, OpenAlex, PubMed; busca de PDFs de acesso aberto
│   ├── alr-pdf/        PDF → Markdown, localização de evidências no texto
│   ├── alr-io/         BibTeX/RIS/Excel/CSV, exportações XLSX, JSON de projeto
│   ├── alr-config/     configurações do app (settings.json), projetos recentes, chaves no cofre do SO
│   ├── alr-jobs/       executor: fila persistida, concorrência, cancelamento, progresso
│   └── alr-sync/       cliente da API de sincronização com a web: autenticação,
│                       pull/push de alterações, arquivos, conflitos
├── app/
│   ├── src-tauri/      comandos Tauri (camada fina sobre os crates), eventos de progresso
│   └── ui/             Svelte + TS
├── sync-api/           contrato da API de sincronização (OpenAPI + JSON Schema),
│                       compartilhado com a versão web
└── tests/fixtures/     PDFs, .bib, .ris, respostas de IA, vetores gerados pelo PHP
```

Regra: `alr-domain` não depende de rede nem de banco. É onde fica a maior parte dos testes e o que garante paridade com a versão web.

### 3.3 Dados no disco

Um projeto = uma pasta:

```
Minha RSL.alrproj/
├── project.db          SQLite (WAL)
├── pdfs/S1.pdf ...
├── markdown/S1.md ...
└── exports/
```

- Biblioteca de projetos recentes e configurações em `%APPDATA%\AILitReview` / `~/.config/ailitreview` (crate `directories`).
- Copiar ou compactar a pasta transfere o projeto inteiro. "Exportar pacote (.zip)" e "Abrir pacote" na interface.
- Esquema: portar as tabelas de domínio do MySQL para SQLite consolidando as 67 migrations num esquema inicial limpo. Renomear de vez os campos em português misturados (`status_selecao_inicial`, `responsavel`, `tipo`, `origem_selecao_inicial`) para um padrão único, mantendo um mapa de nomes para a sincronização com a versão web.
- **Preparado para sincronizar desde o início** (barato agora, caro depois): toda tabela de domínio tem `uuid` (UUIDv7, gerado onde o registro nasce, e chave usada entre sistemas), `created_at`, `updated_at`, `updated_by`, `deleted_at` (lápide em vez de apagar) e `server_rev` (versão do servidor, nula se nunca sincronizado). A camada de repositório grava cada alteração local numa tabela `sync_outbox`, mesmo antes de existir sincronização.
- O `project.db` guarda também `sync_link` (servidor, projeto remoto, cursor do último pull) e `sync_conflicts`.

### 3.4 Tarefas em segundo plano

Substitui a fila do Laravel e os 16 jobs.

- Tabela `tasks` (tipo, alvo, estado, tentativas, erro, payload) e um executor tokio com `Semaphore` por provedor (ex.: OpenRouter 4–8 simultâneas, Ollama 1–2, downloads de PDF 4).
- Ao abrir o projeto, tarefas `running` voltam para `pending` e são retomadas.
- Cancelamento por triagem/extração (`CancellationToken`), "reprocessar só pendentes" como hoje.
- Progresso enviado à interface por eventos Tauri; nada de polling.
- Repetição com backoff para 429/5xx; respeitar `Retry-After`.
- Os pares de jobs "lote + estudo" (`ProcessOpenRouter` + `ProcessOpenRouterStudy` etc.) viram um único tipo de tarefa por estudo, parametrizado por fase (inicial, final, extração, qualidade) e provedor (OpenRouter, Ollama). Isso elimina a duplicação entre os 8 jobs de triagem e extração.

### 3.5 PDF → Markdown sem Python

O pymupdf4llm é Python e o PyMuPDF é **AGPL**. Empacotar Python num instalador é pesado e a licença obrigaria o app inteiro a ser AGPL.

Plano:
1. `alr-pdf` usa PDFium (`pdfium-render`) para extrair caracteres com posição, fonte e tamanho, e gera Markdown com heurísticas: ordem de leitura em colunas, títulos por tamanho de fonte, remoção de cabeçalhos/rodapés repetidos, junção de hifenização, tabelas simples.
2. A biblioteca PDFium vai junto no instalador (binários prontos de `bblanchon/pdfium-binaries` para win-x64 e linux-x64).
3. **Critério de aceite medido**: usar o mesmo teste do README (3 estudos, 23 campos, 136 de 138 trechos localizados com o Markdown do pymupdf4llm). A versão Rust precisa localizar pelo menos o mesmo número de trechos nesses estudos, e a triagem final precisa ler o texto sem perda relevante num corpus de ~30 PDFs reais.
4. Plano B, se o critério não for atingido: conversor externo opcional configurado pelo usuário (caminho para um executável), sem vir no instalador.
5. PDFs escaneados continuam sem Markdown e ficam pendentes, como hoje. OCR fica fora da v1.

### 3.6 Paridade de resultados com a versão web

Coisas que precisam dar o mesmo resultado bit a bit ou quase:

- **Sorteio da amostra de calibração**: o PHP usa `Random\Randomizer(new Mt19937($seed))->shuffleArray()`. Reimplementar o mesmo algoritmo (Mt19937 + a redução de intervalo que o PHP usa) para que a mesma semente sorteie os mesmos estudos. Gerar vetores de teste rodando o PHP.
- Montagem de prompts: ordem das substituições (`[[pico]]` antes do texto do estudo), formato `IC1 - texto`, `[[jsondata]]`, `[[qualityquestions]]`.
- Leitura das respostas (`AiScreeningCriteria`: critério aplica com nota 6 ou 7; resposta não interpretável conta como inclusão na calibração).
- Métricas: kappa de Cohen, recall, precisão, acurácia, bootstrap de IC 95%, selos (aprovado, limítrofe, rejeitado, amostra insuficiente).
- Contagens do PRISMA e regras das etapas (`ProjectStatistics`, `ProjectSteps`).
- Localização de evidências (ignorar quebras, hifenização, acentos, pontuação, símbolos Markdown; casar por início e fim).

Para cada item: fixtures geradas pela versão PHP e testes de ouro no `alr-domain`. Com a sincronização, a paridade deixa de ser só desejável: kappa, PRISMA e consolidação calculados na web e no desktop sobre os mesmos dados precisam coincidir.

### 3.7 Sincronização com a versão web

Objetivo: o mesmo projeto existe no servidor web e em um ou mais desktops. Dois revisores (web + desktop, ou dois desktops) fazem a dupla avaliação sobre os dados do servidor. O desktop continua funcionando off-line e envia o que fez quando houver conexão.

#### 3.7.1 Onde se configura

**Configurações → Servidor web** (vale para o app todo):

| Item | Detalhe |
|---|---|
| Servidores | Lista de servidores (ex.: produção e homologação), cada um com nome e URL. HTTPS obrigatório, exceto `localhost`. |
| Testar conexão | Chama `GET /api/sync/v1/info`; mostra nome e versão do servidor e se a versão da API é compatível com este app. |
| Conectar conta | Abre o navegador padrão na página "Autorizar app desktop" da web (fluxo OAuth com PKCE; o app escuta numa porta livre de `127.0.0.1` para receber o código). Os tokens de acesso e de renovação ficam no cofre do SO. |
| Conta conectada | Nome e e-mail da conta, data da conexão, botão **Desconectar** (revoga o token no servidor e apaga do cofre). |
| Rede | Usar o proxy do sistema (padrão), proxy manual, certificado de CA adicional (redes institucionais que inspecionam HTTPS). |
| Padrões para novos vínculos | Modo de sincronização e o que sincronizar (abaixo), para não repetir em cada projeto. |

**Projeto → Sincronização** (por projeto):

| Item | Detalhe |
|---|---|
| Vincular | **Baixar projeto do servidor** (lista os projetos em que a conta é dona ou colaboradora e cria a pasta `.alrproj`) ou **Enviar este projeto ao servidor** (cria o projeto remoto; só para projetos locais ainda sem vínculo). |
| Modo | Manual (botão **Sincronizar agora**), automático (ao abrir e ao fechar o projeto e a cada N minutos) ou pausado (off-line). |
| O que sincronizar | Planejamento; estudos e metadados; decisões, triagens, extrações e avaliações de qualidade; PDFs (sim/não, limite de tamanho por arquivo); Markdown (baixar ou regerar localmente); entradas e saídas brutas das IAs (podem ser grandes). |
| Estado | Última sincronização, alterações locais pendentes, alterações remotas recebidas, conflitos a resolver, transferências de arquivos em andamento. |
| Histórico | Registro de cada sincronização (quando, quanto subiu e desceu, erros). |
| Desvincular | Mantém a cópia local como projeto independente. |

Um indicador na barra do projeto mostra o estado (sincronizado, pendente, off-line, conflito, erro) e leva a esta tela.

#### 3.7.2 Protocolo

- API versionada em `/api/sync/v1`, descrita em `sync-api/` (OpenAPI + JSON Schema). Os dois lados testam contra o mesmo contrato.
- **Clonar:** `GET /projects/{uuid}/snapshot` devolve o estado atual e um cursor.
- **Receber (pull):** `GET /projects/{uuid}/changes?since={cursor}` devolve as alterações em ordem de revisão do servidor (inclusive lápides) e o novo cursor.
- **Enviar (push):** `POST /projects/{uuid}/changes` com um lote da `sync_outbox`, cada registro com o `server_rev` em que se baseou e um id de lote (repetir o envio não duplica nada). A resposta diz, por registro, aceito (com o novo `server_rev`) ou conflito (com a versão do servidor).
- Ordem de cada sincronização: push, depois pull. Alterações remotas que tocam registros com pendência local passam pela regra de conflitos.
- **Arquivos** (PDF, Markdown): identificados por SHA-256; só transferem quando o hash muda; upload e download retomáveis em partes; em paralelo com o resto e sem bloquear a interface.

#### 3.7.3 Quem pode alterar o quê (evita a maioria dos conflitos)

Espelha as regras da web:

| Dado | Quem altera | Consequência |
|---|---|---|
| Decisões de uma triagem humana | Só o revisor dono daquela triagem | Dois revisores nunca escrevem no mesmo registro; a dupla avaliação não gera conflito. |
| Decisão consolidada do estudo (inclui/exclui da fase) | Dono do projeto | Conflito só se o dono alterar o mesmo estudo em dois lugares. |
| Protocolo, critérios, templates, campos de extração, questões de qualidade | Dono (colaboradores veem) | Idem. |
| Triagem, extração ou avaliação por IA | Quem a executa (o desktop que a criou ou o servidor) | Cada execução de IA tem um **executor**; só ele processa os estudos, e os resultados sobem ao terminar. Evita processar e pagar duas vezes. |
| Chaves de API (OpenRouter, Scopus...) | Não sincronizam | Ficam no cofre de cada máquina. |

O servidor valida as permissões; o desktop só as usa para habilitar ou desabilitar telas.

#### 3.7.4 Conflitos

- Fusão por campo: alterações em campos diferentes do mesmo registro se combinam sem perguntar.
- Mesmo campo alterado nos dois lados desde a última versão comum: vai para **Conflitos a resolver**, mostrando os dois valores, quem alterou e quando; o usuário escolhe "manter o meu" ou "usar o do servidor". Até resolver, o registro não sobe.
- Registro apagado de um lado e editado do outro: conflito, com a opção de restaurar.
- Códigos legíveis (`S12`, `IC3`, `RQ2`) criados off-line podem colidir. Em projeto vinculado, o código criado off-line é provisório e o servidor confirma ou atribui o próximo livre; a mudança aparece no histórico.

#### 3.7.5 Dupla avaliação na prática

1. O dono cria o projeto e a triagem humana do revisor A; o revisor B baixa o projeto no desktop dele.
2. Cada um faz sua triagem (B pode trabalhar off-line) e sincroniza.
3. Kappa, divergências e a calibração por amostra passam a enxergar as duas triagens, na web e no desktop.
4. O dono resolve as divergências e consolida as decisões; os outros recebem na próxima sincronização.

#### 3.7.6 O que a versão web precisa ganhar (trabalho no Laravel, feito depois)

- Migrations: `uuid`, `deleted_at` (SoftDeletes), contador de revisão por projeto e `rev` nas tabelas sincronizadas; preencher `uuid` nos registros existentes.
- Observers dos models para incrementar a revisão em toda alteração feita pela própria web, não só pela API.
- Autenticação de apps: servidor OAuth 2 com Authorization Code + PKCE para cliente público (Laravel Passport), escopo `sync`, redirecionamento para `http://127.0.0.1` com qualquer porta (RFC 8252), tokens de renovação, e a página "Autorizar app desktop", com lista de dispositivos conectados e revogação no perfil.
- Endpoints de 3.7.2 seguindo o contrato `sync-api/`, com as regras de 3.7.3.
- Armazenamento de arquivos por hash (S3) e upload em partes.
- Executor das execuções de IA: os jobs do servidor ignoram triagens cujo executor é um desktop.
- Testes de contrato usando os mesmos exemplos de `sync-api/`.

## 4. Fases

Estimativas para 1 desenvolvedor em tempo integral familiarizado com Rust. Cada fase termina com algo utilizável.

### Fase 0 — Fundação (1–2 semanas)
- Workspace Cargo, Tauri 2 + Svelte, `LICENSE` MIT, CI no GitHub Actions (matriz `windows-latest` e `ubuntu-22.04`), `clippy`, `rustfmt`, testes, `cargo-deny` para licenças e vulnerabilidades.
- Esquema SQLite inicial com os campos de sincronização (`uuid`, `updated_at`, `updated_by`, `deleted_at`, `server_rev`) e a `sync_outbox` gravada pela camada de repositório; migrations embutidas; criar/abrir/fechar projeto (pasta `.alrproj`), lista de recentes.
- Layout base: menu lateral do projeto, menu "Etapas da revisão", espaço reservado para o indicador de sincronização.
- Configurações: chaves no cofre do SO, URL do Ollama, e-mail de contato. As Configurações são organizadas em seções para receber **Servidor web** na Fase 8; na v1 essa seção não aparece.
- **Entrega:** app instala e abre nos dois sistemas, cria projeto vazio.
- **Estado (2026-12-07):** implementada e verificada no Windows 11: criar, abrir e fechar projeto, informações gerais do projeto, recentes, configurações, chaves no Gerenciador de Credenciais, interface em pt-BR e inglês, instaladores NSIS e MSI gerados. Pendências: rodar o CI no GitHub e testar no Linux (compilação, cofre Secret Service, AppImage/deb/rpm); fallback de chaves em arquivo cifrado quando não há cofre no Linux; instalador MSI só em inglês.

### Fase 1 — Planejamento (2–3 semanas)
- Protocolo, RQs, ICs, ECs, strings de busca (com base de API vinculada).
- Framework de perguntas (PICO, PICOS/PICOT, PICOC, PCC, SPIDER, PEO, personalizado), geração de rascunho de string (genérico, Scopus, IEEE, PubMed, OpenAlex) com intervalo de datas.
- Templates de prompt por fase, "Inserir exemplo", copiar de outro projeto.
- Exportar/importar o JSON de planejamento **no mesmo formato da versão web** (compatível nos dois sentidos).
- Etapas da revisão e estatísticas.
- **Entrega:** um projeto web pode ter seu planejamento importado no desktop.
- **Estado (2026-12-07):** implementada e verificada no Windows 11:
  - telas de framework (com rascunhos por base e "Usar como nova string de busca"), strings de busca, RQs, ICs, ECs e templates por tipo (variáveis clicáveis, "Inserir exemplo", aviso de variável obrigatória, cópia de outro projeto);
  - exportar e importar o JSON da web, e criar um projeto novo a partir de um arquivo exportado;
  - menu de etapas com o estado de cada uma.
  - As questões de qualidade e os limites da calibração já são guardados e viajam no JSON; as telas deles ficam para as Fases 6 e 4.
  - A ida e volta exportar → importar → exportar tem teste automatizado.
  - Pendência: importar no desktop um arquivo exportado pela web real e exportar de volta para a web, para confirmar a compatibilidade com dados de produção.

### Fase 2 — Corpus de estudos (3–4 semanas)
- Tabela de estudos com filtros (base, fase, calibração, extraído), paginação virtual para milhares de linhas.
- Importação Excel/CSV, BibTeX/RIS (porta do `BibliographyParser`, incluindo acentos LaTeX), cadastro manual.
- PDFs: anexar, substituir, upload em lote com associação por nome (`S1.pdf`); conversão para Markdown em segundo plano (`alr-pdf`).
- Remoção de duplicados.
- Busca em IEEE, Scopus, OpenAlex, PubMed com "carregar mais / carregar tudo (até 2.000)" e "selecionar os que não estão no projeto".
- **Entrega:** corpus completo montado no desktop.
- **Estado (2026-12-07):** dividida em 2a (corpus, PDFs, duplicados), 2b (busca nas APIs) e 2c (PDF → Markdown).
  - **2a implementada e verificada no Windows 11:**
    - tabela virtual com busca, filtros e ordenação natural (3.003 estudos sem travar);
    - importação de CSV/Excel, RIS e BibTeX com prévia, linhas ignoradas e acentos LaTeX;
    - cadastro e edição manual;
    - PDFs: anexar/substituir/remover, lote por nome (`S1.pdf`) e associação manual dos que não batem;
    - tela de duplicados com painel lateral, critérios, "Salvar e próximo", remoção automática (cria o EC "Duplicate Study"), "Incluir os sem decisão" e planilha XLSX dos incluídos.
  - Os campos do estudo foram renomeados para inglês; o mapa para a web está na migration `0003_studies.sql`.
  - **2b implementada e verificada no Windows 11:**
    - crate `alr-sources` (reqwest + rustls/ring, sem OpenSSL nem aws-lc) com IEEE, Scopus (COMPLETE com volta para STANDARD), OpenAlex e PubMed (esearch + efetch), mesmos tamanhos de página, limites e normalização da web;
    - tela "Buscar nas bases": string editável, chaves no cofre do sistema, carregar mais / carregar tudo (até 2.000, com parar), "Já no projeto" por DOI ou título, ocultar existentes, selecionar os novos e adicionar como estudos ("OpenAlex API" etc., ligados à string);
    - testado com OpenAlex na interface (900 estudos adicionados em 3,8 s) e erro HTTP 403 de chave IEEE falsa; PubMed só pelo exemplo `cargo run -p alr-sources --example live`; Scopus e IEEE ainda sem teste com chaves reais.
  - **2c implementada e verificada no Windows 11 (2026-12-08):**
    - crate `alr-pdf`: PDFium (chromium/8179, BSD/Apache) via `pdfium-render`, carregado em tempo de execução; layout em Rust puro (colunas e barras laterais, cabeçalhos/rodapés e números de página e de linha removidos, títulos por tamanho/negrito/numeração, negrito/itálico/sobrescrito, hifenização, tabelas simples, parágrafos que continuam entre colunas e páginas);
    - `scripts/fetch-pdfium.sh` baixa a biblioteca com SHA-256 fixo para `app/src-tauri/pdfium/` (fora do git), que entra no instalador como recurso;
    - fila em segundo plano: grava `markdown/<pdf>.md` e `studies.md_path`; falhas (sem texto, protegido por senha, ilegível, arquivo sumido) ficam em `markdown_failures`, só local; status na tela de estudos, "Ver texto", "Extrair de novo" e "Tentar de novo";
    - comparado com pymupdf4llm 1.28.2 (o da web) em 13 PDFs variados: 516 de 520 frases da referência encontradas no nosso texto; 0,05–0,5 s por PDF contra 3–28 s.
  - Limitações: tabelas mais simples que as do pymupdf; PDF escaneado fica sem texto (OCR fora da v1); Linux ainda sem teste.

### Fase 3 — Executor e clientes de IA (2 semanas)
- `alr-jobs` (3.4) e `alr-llm`: OpenRouter (catálogo de modelos com cache de 6 h, `reasoning.supported_efforts`, tokens, tokens de raciocínio, custo em USD) e Ollama (`/api/chat`, listar modelos locais).
- Tela de modelos disponíveis.
- **Entrega:** chamadas de teste e fila funcionando, com cancelamento e retomada.
- **Status:** implementada e verificada no Windows 11 (2026-12-08).
  - `alr-llm` (reqwest + rustls/ring):
    - OpenRouter com o mesmo corpo do job da web (temperatura padrão 0,7, `reasoning.effort`), tokens, tokens de raciocínio, custo e erro dentro de resposta 200;
    - Ollama com `/api/chat` sem streaming e `/api/tags`;
    - os níveis de esforço foram portados do `ReasoningEffort.php`, com os mesmos casos de teste, para `alr-domain::llm`.
  - `alr-jobs`:
    - fila na tabela `tasks` do projeto (só local, migration `0005`);
    - limite por provedor (OpenRouter 4, Ollama 1);
    - nova tentativa em 429/5xx/rede com `Retry-After` (até 300 s) ou espera crescente (2 s a 60 s), até 5 tentativas;
    - cancelar grupo (inclusive as que estão rodando), reprocessar falhas;
    - ao fechar o projeto, as tarefas em andamento voltam para a fila e são retomadas ao abrir;
    - progresso pelo evento `tasks-changed`.
  - Tela "Modelos de IA":
    - "Meus modelos" fica no nível do app (`models.json` na pasta de configuração), não do projeto; na web é por usuário (`available_models`);
    - Ollama: modelos instalados, com aviso quando ele não responde;
    - OpenRouter: catálogo com cache de 6 h em memória e em disco, busca, ordenação e filtros;
    - testar modelo com resposta, tokens, custo, tempo e JSON bruto.
  - A fila foi verificada por testes (servidor simulado com 429 e `Retry-After`, cancelamento, desligar e retomar). A triagem por IA da Fase 4 é a primeira tela que põe tarefas nela.
  - Sem teste ainda: chamada real ao OpenRouter com chave e Ollama rodando.

### Fase 4 — Seleção inicial e calibração (3–4 semanas)
- Triagens Humana, OpenRouter e Ollama; escopo `all`/`sample`/`rest`; temperatura e esforço de raciocínio fixos após a criação.
- Janela do estudo com decisão, comentário, Likert por critério, comparação entre várias saídas de IA, "incluir todos os N/A" com confirmação.
- Calibração por amostra nos 6 passos, com limites por projeto.
- Exportar/importar triagens entre revisores (seção 2).
- XLS da fase (com a aba "Screening" da configuração e a coluna de origem da decisão).
- **Entrega:** seleção inicial completa, incluindo kappa entre dois revisores.
- **Status:** implementada; backend coberto por testes, interface verificada no Windows 11 com um projeto de teste (2026-12-08). Falta a chamada real a um modelo e a conferência do sorteio com vetores do PHP.
  - Banco (migration `0006`): triagens, respostas por estudo, critérios marcados por triagem, calibração e estudos da amostra; `studies.rowid` preservado, porque o sorteio embaralha os ids como a web. As migrations rodam numa conexão com chaves estrangeiras desligadas e conferem `PRAGMA foreign_key_check` ao final (o sqlx 0.8 não aceita `-- no-transaction` no SQLite).
  - Triagens Humana, OpenRouter e Ollama, com escopo `all`/`sample`/`rest`; modelo, template, temperatura (0,1 se vazia) e esforço fixos após a criação; esforço validado contra os níveis do modelo.
  - Triagem por IA na fila da Fase 3 (tipo `initialScreening`, grupo = triagem): prompt do template com os critérios, notas Likert por critério, decisão, tokens, custo, duração e erro; "processar pendentes", "reprocessar tudo" e cancelar.
  - Aba Estudos: decisão do estudo ou de uma triagem humana, critérios, comentário, anterior/próximo, filtros por decisão, calibração (amostra, resto, divergências, revisão, IA) e por triagem; todas as triagens do estudo, com a resposta da IA (notas, bruto e prompt); "incluir os sem decisão" pede uma segunda confirmação se houver estudos marcados para revisão.
  - Aba Triagens: progresso, custo, fila, mudar a data, apagar, XLSX da triagem (abas "Studies" e "Screening"), kappa e matriz 2×2 entre duas triagens.
  - Troca entre revisores: arquivo `.alr-screening.json`; a importação casa estudos por uuid, DOI e título normalizado e critérios pelo código, e reimportar atualiza a mesma triagem.
  - Calibração nos 6 passos, com limites por projeto: sorteio com semente (Mt19937 e `shuffleArray` do PHP portados), aumentar e apagar a amostra, referência, kappa entre as duas primeiras triagens humanas, métricas com IC de 95% por bootstrap (semente da calibração + número da triagem), selos e motivos, sugestão, aplicar ao resto com 1 a 3 execuções (confirmação para "no limite"), consolidar sem sobrescrever decisões humanas e com o resumo e os motivos de revisão.
  - XLSX dos incluídos com a coluna "Decision source".
  - Paridade do sorteio: `scripts/php/random_vectors.php` gera os vetores do PHP; `cargo test -p alr-domain --test php_parity` os confere quando o arquivo `crates/alr-domain/tests/fixtures/php_random.json` existe.

### Fase 5 — Seleção final e PDFs de acesso aberto (2–3 semanas)
- Triagem final com `[[fullstudy]]`, abas PDF (pdf.js) e Artigo (Markdown).
- Busca de PDFs de acesso aberto pelo DOI, com as mesmas regras (sem literatura cinzenta, só versões publicadas/aceitas) e a lista de links para abrir no navegador quando o editor bloqueia download.
- **Entrega:** seleção final completa.
- **Status:** implementada; backend coberto por testes e a busca de PDFs conferida nas APIs reais (OpenAlex/Crossref) com um DOI aberto e um bloqueado (2026-12-10). Falta verificar a interface no Windows 11 com o projeto de teste e a chamada real a um modelo.
  - Banco (migration `0007`): `final_screenings` e `final_screening_studies`, iguais às da seleção inicial sem escopo nem calibração. O código de triagem é um só, parametrizado pela fase.
  - Triagem final só sobre os incluídos na seleção inicial; `[[fullstudy]]` recebe o Markdown do PDF e `[[abstract]]` fica vazio. Estudo sem texto grava uma resposta vazia (custo 0) e continua pendente; texto ainda em extração vira nova tentativa. No Ollama, `num_ctx` 32768.
  - Etapa feita quando todo estudo incluído na inicial tem decisão final. Tabela, filtros, decisão do estudo ou de uma triagem humana, XLSX da triagem e dos incluídos (aba "Final Selection") e troca de triagens entre revisores (`phase` no arquivo; arquivos antigos contam como da seleção inicial).
  - Painel do estudo com abas Dados, PDF (pdf.js 6, carregado sob demanda; páginas desenhadas ao rolar, zoom) e Artigo (o texto que a IA recebe).
  - Busca de PDFs abertos pela fila (tipo `openAccessPdf`, 4 em paralelo): Crossref descarta literatura cinzenta; OpenAlex (e Europe PMC pelo PMCID) e Unpaywall (com o e-mail de contato) confirmam a versão aberta publicada/aceita; só então entram Crossref, CORE (com chave) e a página do DOI (`citation_pdf_url`). Até 50 MB e só arquivos que começam com `%PDF`. Quando o editor bloqueia, a tela lista os links para abrir no navegador e oferece o envio de PDFs em lote.

### Fase 6 — Extração e avaliação de qualidade (3–4 semanas)
- Campos de extração, extrações humana e por IA com `_evidence`, destaque por cor no artigo, legenda e "mostrar no artigo".
- Avaliação de qualidade (fase opcional): questões com dimensão e notas, avaliações humana e IA, total por estudo, Excel.
- **Entrega:** extração e qualidade com as mesmas saídas da web.
- **Status:** implementada; backend coberto por testes (`crates/alr-store/tests/appraisal.rs`) (2026-12-10). Falta verificar a interface no Windows 11 com o projeto de teste e a chamada real a um modelo.
  - Banco (migration `0008`): `extraction_fields`, `extractions`, `extraction_studies`, `extraction_values`, `quality_assessments`, `quality_assessment_studies` e `quality_scores`. Extração e qualidade compartilham o código de execução (`RunPhase`), a fila (tipos `extraction` e `qualityAssessment`, grupo = execução) e a criação (o mesmo diálogo das triagens, sem escopo nem esforço de raciocínio).
  - Só os incluídos na seleção final. Prompts com as substituições da web (`[[jsondata]]`, `[[qualityquestions]]`, `[[fullstudy]]`); no Ollama, `num_ctx` 20000. Sem texto completo: linha vazia (custo 0) e o estudo fica pendente.
  - Respostas: campos pelo código (`ED<n>`) ou pelo nome, valores convertidos como no PHP; notas que não são opção viram nulas com o aviso "Score given by the AI is not one of the options" na justificativa; `_evidence` com até 5 trechos de 600 caracteres por campo ou questão.
  - Diferenças deliberadas: códigos de campo únicos; código vazio na edição gera o próximo; campos em ordem natural.
  - Tela: abas de campos/questões (com editor de opções) e de execuções (progresso, processar pendentes/todos, cancelar, XLSX, excluir). A tela da execução tem a lista de estudos, o formulário (Sim/Não/N/A, número ou texto; opções de nota, justificativa e total) e o leitor com abas Artigo e PDF. No Artigo, o Markdown é montado sem `innerHTML` e os trechos da IA são destacados por cor, com legenda (achados/total), liga/desliga e "mostrar no artigo" (porta do `extraction-evidence` da web).
  - Planilhas: "Extraction Data" (`Study ID`, `Study Name`, `nome (código)`) e "Quality assessment" (notas, Total, Maximum, justificativas) mais a aba "Questions".

### Fase 7 — Relatório e PRISMA (2–3 semanas)
- Relatório na tela e para impressão (gerar PDF pela impressão do WebView ou HTML → PDF), seções de calibração e qualidade.
- Diagrama PRISMA 2020 com ajustes manuais, exportação SVG e PNG; checklist de 42 itens com "Registrado na ferramenta" e exportação XLSX; Sankey.
- **Entrega:** paridade funcional com a versão web (v1.0 candidata).
- **Status:** implementada; backend coberto por testes (`crates/alr-domain/src/prisma.rs` e `crates/alr-store/tests/report.rs`) e interface verificada no Windows 11 com o projeto de teste (2026-12-10). Não testados na interface: o diálogo de impressão, o diálogo de salvar HTML e a confirmação de "Restaurar".
  - Sem migration: o diagrama usa `project.prisma_flow` e o checklist `project.prisma_checklist`, no mesmo JSON da web (`{"numbers":{...},"reasons_text":""}` e `{"<id>":{"status","location","notes"}}`).
  - Diagrama: números calculados como no `PrismaFlow.php` (bases em ordem de primeira ocorrência, motivos de exclusão por contagem e código natural, "No reason recorded"), avisos (não deduplicado, triagem ou avaliação pendente, não obtidos, vários motivos) e SVG com o mesmo layout do PHP. Até 12 números ajustáveis e o texto dos motivos; ajustados aparecem marcados. Exporta SVG (com título) e PNG (canvas em escala 2).
  - Checklist: 42 itens em inglês, situação, local e notas; "Registrado na ferramenta" com o texto que o projeto já documenta (itens 4–11, 16a, 16b, 17 e 18); XLSX com seções mescladas e a citação. A etapa fica feita com os 42 respondidos.
  - Relatório: respostas das RQs (etapa feita quando todas têm resposta) e documento com protocolo, strings, critérios, RQs, revisores, Sankey, diagrama PRISMA, estudos, duplicados, seleções (com triagens e calibração), extração e qualidade. Imprimir usa a impressão do WebView (só o documento); "Salvar HTML" grava um arquivo autônomo.
  - O diagrama e o checklist ficam em inglês, como na web, porque vão para o manuscrito; a interface é traduzida.

### Fase 8 — Sincronização com a web (4–6 semanas no desktop)
Depende da API da web (3.7.6). O contrato `sync-api/` é escrito antes, logo após a Fase 0, para que web e desktop avancem em paralelo; até a API existir, o `alr-sync` é testado contra um servidor simulado gerado do contrato.
- Configurações → Servidor web e Projeto → Sincronização (3.7.1), com indicador de estado na barra do projeto.
- Conexão de conta pelo navegador (OAuth com PKCE e redirecionamento para `127.0.0.1`); tokens no cofre do SO, renovação automática; ao desconectar, o token local é apagado (a revogação no servidor é feita na web).
- Clonar, push/pull, arquivos por hash com transferência retomável, sincronização automática.
- Tela de conflitos e histórico de sincronizações.
- Executor das execuções de IA respeitado nos dois lados.
- Troca de triagens por arquivo (seção 2) continua disponível para quem não usa servidor.
- **Entrega:** dupla avaliação entre web e desktop sobre os dados do servidor. "Baixar projeto do servidor" também resolve a migração de quem já usa a web, então o importador direto do MySQL deixa de ser necessário.
- **Status:** implementada no desktop (2026-12-13): migration `0009`, sincronização no `alr-store` (outbox compactada, aplicação do pull, conflitos, histórico), o crate `alr-sync` (OAuth PKCE em loopback, cliente, push/pull, arquivos por hash retomáveis, clonar e vincular, testado contra um servidor simulado em wiremock), sincronização automática e antes de fechar, executor respeitado, e as telas (Servidor web, Sincronização, indicador, Baixar do servidor). Falta o teste ponta a ponta com a API real da web; desconectar não revoga no servidor, porque a API não tem esse endpoint (a revogação é feita na web). Antes: contrato escrito em `sync-api/` (2026-12-10): OpenAPI 3.1, JSON Schemas das 27 entidades e das mensagens, exemplos válidos e inválidos e as regras de fusão, permissões, compactação da outbox, arquivos e versões (`sync-api/README.md`). O crate `alr-sync` existe só com os testes do contrato (`cargo test -p alr-sync`); `alr-store` confere as colunas das tabelas contra o contrato (`sync_contract`). Ajuste feito no desktop: colunas JSON (`evidence`, `prisma_flow`, `prisma_checklist`) vão para a outbox como valor JSON. Decidido com o usuário: só o dono cria execuções; cada pessoa usa a própria chave de API (a execução por IA roda com a chave do responsável, nunca a de outra conta); templates globais da web não sincronizam.

### Fase 9b — Extras (opcional, depois da v1)
- RAG de verdade para responder RQs: dividir o Markdown dos estudos incluídos em trechos, embeddings via Ollama (`/api/embed`) ou OpenRouter, busca vetorial local (`sqlite-vec`), resposta com citações dos estudos.
- OCR opcional para PDFs escaneados.

### Fase 9 — Distribuição (1–2 semanas, em paralelo com a 7)
- **Windows:** instalador NSIS e MSI, WebView2 via bootstrapper, assinatura de código (Authenticode; sem ela o SmartScreen avisa na instalação).
- **Linux:** AppImage, `.deb` e `.rpm`; compilar em Ubuntu 22.04 para um glibc antigo o suficiente; Flatpak depois, se houver demanda.
- PDFium empacotado como recurso por plataforma.
- `tauri-plugin-updater` com atualizações assinadas publicadas em GitHub Releases.
- Testes manuais em Windows 10/11, Ubuntu 22.04/24.04 e Fedora.
- **Status:** em andamento (2026-12-14). Já prontos desde a Fase 0: alvos NSIS/MSI/AppImage/deb/rpm, bootstrapper do WebView2 e PDFium como recurso (`scripts/fetch-pdfium.sh`, SHA-256 fixo). Feito agora: `tauri-plugin-updater` com chave de assinatura (pública no `tauri.conf.json`, privada nos secrets do GitHub), aviso de versão nova e "Verificar atualizações" em Configurações, e o workflow `release.yml` (tag `v*` → Release em rascunho com instaladores e `latest.json`). Decidido com o usuário: sem assinatura Authenticode por ora (o workflow fica pronto para recebê-la) e o repositório passa a ser público para o updater. A Fase 9b (RAG, OCR) não será feita. Falta: primeira release de teste e os testes manuais nos sistemas.

**Total estimado no desktop:** 21–30 semanas até a v1.0, sem sincronização (fases 0–7 e 9, decidido); a sincronização (Fase 8, 4–6 semanas) entra numa versão seguinte. O trabalho na web (3.7.6) é à parte; estimativa inicial de 4–6 semanas, a refinar quando o contrato estiver escrito.

## 5. Testes

- `alr-domain`: testes de ouro contra fixtures geradas pelo PHP (seção 3.6). Converter os testes existentes (`ReasoningEffortTest`, `ScreeningReasoningEffortTest`).
- Clientes HTTP: `wiremock` com respostas gravadas de OpenRouter, Ollama, IEEE, Scopus, OpenAlex, PubMed, Unpaywall, Crossref, CORE.
- `alr-store`: banco SQLite temporário por teste.
- Interface: Playwright contra o build Tauri (ou `tauri-driver` + WebDriver) nos fluxos principais.
- Corpus de referência: um projeto real pequeno (≈50 estudos, 10 PDFs) rodado nas duas versões, comparando contagens do PRISMA, decisões consolidadas, XLS e evidências localizadas.

## 6. Riscos

| Risco | Impacto | Mitigação |
|---|---|---|
| Markdown do PDFium pior que o do pymupdf4llm | IA lê pior o texto completo; menos evidências localizadas | Critério de aceite medido (3.5), plano B com conversor externo |
| Licença AGPL do PyMuPDF | Obrigaria o app a ser AGPL se empacotado | Não empacotar PyMuPDF |
| Diferenças do WebKitGTK no Linux (PDF, fontes, impressão) | Telas e relatório diferentes entre sistemas | pdf.js, fontes embutidas, testar impressão cedo (fase 0) |
| Secret Service ausente em alguns Linux | Chaves não salvam | Fallback com arquivo cifrado |
| Paridade do sorteio Mt19937 | Calibração não reproduzível entre versões | Vetores de teste do PHP |
| `StudyController` com 2.786 linhas e regras espalhadas | Regras esquecidas na porta | Inventário de rotas (146) e regras antes da fase 2; uma checklist por rota |
| Esquema do desktop e da web divergirem com o tempo | Sincronização quebra a cada versão | Contrato `sync-api/` versionado e testado nos dois lados; o app recusa sincronizar com versão de API incompatível e avisa |
| Cálculos diferentes entre web e desktop | Kappa ou PRISMA diferentes para os mesmos dados | Fixtures de paridade (3.6) rodando nos dois lados |
| Conflitos frequentes confundirem o usuário | Perda de decisões ou desistência da sincronização | Propriedade por revisor (3.7.3) elimina o caso comum; fusão por campo; nada sobe sem resolução |
| Volume de PDFs na primeira sincronização | Clonagem lenta | Opção de não baixar PDFs, transferência em segundo plano e retomável, Markdown regerado localmente |
| Atraso na API da web | Fase 8 parada | Servidor simulado a partir do contrato; a v1 do desktop já sai sem sincronização (decidido) |
| Login pelo navegador bloqueado (firewall local recusando a porta em `127.0.0.1`, navegador padrão ausente em Linux mínimo) | Usuário não consegue conectar | Mensagem clara com o endereço para abrir manualmente; testar em Windows com antivírus comuns e em Linux sem `xdg-open` configurado |
| Sem assinatura de código no Windows | Avisos do SmartScreen | Orçar certificado ou Azure Trusted Signing |

## 7. Decisões a confirmar antes de começar

1. ~~Frontend?~~ **Decidido (2026-12-07):** Svelte 5 + TypeScript.
2. ~~Armazenamento?~~ **Decidido (2026-12-07):** um arquivo por projeto (pasta `.alrproj` com `project.db`, PDFs e Markdown, seção 3.3).
3. ~~Sincronização na v1?~~ **Decidido (2026-12-07):** a v1.0 sai sem sincronização; o trabalho em dupla na v1 usa a troca de arquivos de triagem. A sincronização (Fase 8) vem numa versão seguinte, quando a API da web existir. O esquema continua preparado para ela desde a Fase 0.
4. ~~Autenticação do desktop na web?~~ **Decidido (2026-12-07):** login pelo navegador (OAuth com PKCE e redirecionamento para `127.0.0.1`). Sem a opção de colar token.
5. ~~Licença?~~ **Decidido (2026-12-07):** MIT, a mesma da versão web. Consequência: nenhuma dependência copyleft forte (GPL/AGPL) pode entrar no app distribuído, o que confirma a exclusão do PyMuPDF (seção 3.5). O CI roda `cargo-deny` (licenças permitidas: MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, Unicode) e `license-checker` no frontend; o instalador inclui um arquivo `THIRD_PARTY_LICENSES` gerado (`cargo-about`), com as licenças do PDFium e do pdf.js.
6. **Certificado de assinatura** para Windows. *(em aberto)*

## 8. Próximos passos

1. Decidir o certificado de assinatura para Windows (único item em aberto da seção 7; não bloqueia o início, só a Fase 9).
2. Fazer o inventário das 146 rotas e das regras de negócio dos controllers (principalmente `StudyController`, `InitialScreeningController`, `FinalScreeningController`), marcando o que vai para `alr-domain`.
3. Gerar as fixtures de paridade a partir da versão PHP (prompts, parsing, métricas, sorteio, PRISMA).
4. Prova de conceito de 1 semana do `alr-pdf` com 10 PDFs reais, comparando com pymupdf4llm. É o maior risco técnico e decide se o plano segue sem Python.
5. Iniciar a Fase 0 já com os campos de sincronização no esquema.
6. ~~Escrever o contrato `sync-api/` (OpenAPI) junto com o planejamento da mudança na web, para os dois lados seguirem em paralelo.~~ **Feito (2026-12-10):** ver `sync-api/README.md`.
