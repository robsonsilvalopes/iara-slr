<script lang="ts">
  import { t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import Sankey from "../../lib/Sankey.svelte";
  import { formatNumber } from "../../lib/models";
  import type { ProjectReport, ReportStudy, Screening, Seal } from "../../lib/types";

  /**
   * The project report (the web's `report_print`, with the calibration and quality sections). The
   * style comes from `REPORT_CSS`: the same document goes to print and to the HTML.
   */
  let { report, prismaSvg }: { report: ProjectReport; prismaSvg: string | null } = $props();

  type Phase = "duplicates" | "initial" | "final";

  const info = $derived(report.info);
  const generated = new Date().toLocaleString();

  function statusOf(s: ReportStudy, phase: Phase): boolean | null {
    return phase === "duplicates" ? s.duplicates : phase === "initial" ? s.initial : s.finalStatus;
  }

  function decided(phase: Phase): ReportStudy[] {
    return report.studies.filter((s) => statusOf(s, phase) !== null);
  }

  function countOf(phase: Phase, value: boolean): number {
    return report.studies.filter((s) => statusOf(s, phase) === value).length;
  }

  function codes(s: ReportStudy, phase: Phase, kind: "inclusion" | "exclusion"): string {
    return s.criteria[phase]?.[kind].join(", ") || "—";
  }

  function limit(text: string | null, n = 200): string {
    if (!text) return "—";
    return text.length > n ? `${text.slice(0, n)}...` : text;
  }

  function f3(v: number | null | undefined): string {
    return v === null || v === undefined ? "—" : v.toFixed(3);
  }

  function ci(i: { low: number | null; high: number | null } | undefined): string {
    return i && i.low !== null ? `${f3(i.low)} – ${f3(i.high)}` : "—";
  }

  function score(v: number | null): string {
    if (v === null) return "—";
    return Number.isInteger(v) ? String(v) : String(Math.round(v * 100) / 100);
  }

  /** The approval seal comes with the web's key (`waiting_reference`). */
  function sealText(seal: string): string {
    const key = seal.replace(/_(\w)/g, (_, c: string) => c.toUpperCase()) as Seal;
    return t(`calibration.seal.${key}` as MessageKey);
  }

  function text(v: unknown): string {
    return typeof v === "string" && v ? v : "";
  }

  function num(v: unknown): number | null {
    return typeof v === "number" ? v : null;
  }

  const svgUrl = $derived(prismaSvg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(prismaSvg)}` : null);
</script>

{#snippet screeningsTable(list: Screening[])}
  {#if list.length > 0}
    <h3>{t("report.screenings")}</h3>
    <table>
      <thead>
        <tr>
          <th>{t("report.col.name")}</th>
          <th>{t("report.col.type")}</th>
          <th>{t("report.col.model")}</th>
          <th>{t("report.col.template")}</th>
          <th>{t("report.col.responsible")}</th>
          <th>{t("report.col.date")}</th>
        </tr>
      </thead>
      <tbody>
        {#each list as s (s.uuid)}
          <tr>
            <td>#{s.number} {s.name}</td>
            <td>{t(`screening.kind.${s.kind}` as MessageKey)}</td>
            <td>{s.modelName ?? s.modelId ?? "—"}</td>
            <td>{s.templateName ?? "—"}</td>
            <td>{s.reviewerName ?? "—"}</td>
            <td>{s.date.slice(0, 10) || "—"}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
{/snippet}

{#snippet badge(value: boolean | null)}
  {#if value === true}
    <span class="badge in">{t("decision.include")}</span>
  {:else if value === false}
    <span class="badge out">{t("decision.exclude")}</span>
  {:else}
    <span class="badge na">{t("decision.na")}</span>
  {/if}
{/snippet}

{#snippet phaseSection(phase: Phase, title: string, empty: string)}
  <h2>{title}</h2>
  <p class="counts">
    <strong>{t("report.included")}:</strong>{countOf(phase, true)} · <strong>{t("report.excluded")}:</strong>{countOf(phase, false)}
  </p>
  {#if phase === "initial"}{@render screeningsTable(report.initialScreenings)}{/if}
  {#if phase === "final"}{@render screeningsTable(report.finalScreenings)}{/if}
  {@const list = decided(phase)}
  {#if list.length > 0}
    {#if phase !== "duplicates"}<h3>{t("report.results")}</h3>{/if}
    <table>
      <thead>
        <tr>
          <th>{t("studies.col.id")}</th>
          <th>{t("studies.col.title")}</th>
          <th>{t("report.col.status")}</th>
          <th>{t("step.inclusionCriteria")}</th>
          <th>{t("step.exclusionCriteria")}</th>
        </tr>
      </thead>
      <tbody>
        {#each list as s (s.uuid)}
          <tr>
            <td class="code">{s.customId}</td>
            <td>{s.name}</td>
            <td>{@render badge(statusOf(s, phase))}</td>
            <td>{codes(s, phase, "inclusion")}</td>
            <td>{codes(s, phase, "exclusion")}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">{empty}</p>
  {/if}
{/snippet}

<article class="report-doc">
  <h1>{info.name}</h1>
  <p class="generated">{t("report.generated", { date: generated })}</p>

  <h2>{t("report.protocol")}</h2>
  {#if ![info.description, info.objective, info.researchTimeInterval, info.area, info.typeOfPublication, report.frameworkText].some(Boolean)}
    <p class="muted">{t("report.none")}</p>
  {/if}
  {#each [["description", info.description], ["objective", info.objective], ["researchTimeInterval", info.researchTimeInterval], ["area", info.area], ["typeOfPublication", info.typeOfPublication]] as const as [key, value] (key)}
    {#if value}
      <h4>{t(`info.${key}` as MessageKey)}</h4>
      <pre>{value}</pre>
    {/if}
  {/each}
  {#if report.frameworkText}
    <h4>{t("step.questionFramework")}</h4>
    <pre>{report.frameworkText}</pre>
  {/if}

  <h2>{t("step.searchStrings")}</h2>
  {#if report.searchStrings.length > 0}
    <table>
      <thead><tr><th>{t("studies.col.database")}</th><th>{t("report.col.string")}</th></tr></thead>
      <tbody>
        {#each report.searchStrings as s (s.uuid)}
          <tr><td>{s.database}</td><td>{s.string}</td></tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">{t("report.none")}</p>
  {/if}

  {#each [["inclusionCriteria", report.inclusion], ["exclusionCriteria", report.exclusion]] as const as [key, items] (key)}
    <h2>{t(`step.${key}` as MessageKey)}</h2>
    {#if items.length > 0}
      <table>
        <thead><tr><th>{t("list.code")}</th><th>{t("report.col.criterion")}</th></tr></thead>
        <tbody>
          {#each items as c (c.uuid)}
            <tr><td class="code">{c.customId}</td><td>{c.text}</td></tr>
          {/each}
        </tbody>
      </table>
    {:else}
      <p class="muted">{t("report.none")}</p>
    {/if}
  {/each}

  <h2>{t("report.questionsAnswers")}</h2>
  {#if report.researchQuestions.length > 0}
    <table>
      <thead><tr><th>{t("list.code")}</th><th>{t("report.col.question")}</th><th>{t("list.answer")}</th></tr></thead>
      <tbody>
        {#each report.researchQuestions as q (q.uuid)}
          <tr><td class="code">{q.customId}</td><td>{q.text}</td><td>{q.answer || "—"}</td></tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">{t("report.none")}</p>
  {/if}

  <h2>{t("report.reviewers")}</h2>
  <p>{report.reviewers.join(", ") || "—"}</p>

  <h2>{t("sankey.title")}</h2>
  <div class="figure"><Sankey numbers={report.sankey} /></div>
  {#if svgUrl}
    <h3>{t("prisma.flowTitle")}</h3>
    <div class="figure"><img src={svgUrl} alt={t("prisma.flowTitle")} /></div>
  {/if}

  <h2>{t("report.allStudies")}</h2>
  {#if report.studies.length > 0}
    <table>
      <thead>
        <tr><th>{t("studies.col.id")}</th><th>{t("studies.col.title")}</th><th>DOI</th><th>{t("report.col.abstract")}</th></tr>
      </thead>
      <tbody>
        {#each report.studies as s (s.uuid)}
          <tr><td class="code">{s.customId}</td><td>{s.name}</td><td>{s.doi ?? "—"}</td><td>{limit(s.abstract)}</td></tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">{t("report.none")}</p>
  {/if}

  {@render phaseSection("duplicates", t("report.duplicates"), t("report.noneDecided"))}
  {@render phaseSection("initial", t("step.initialSelection"), t("report.noneDecided"))}

  {#if report.calibration}
    {@const r = report.calibration}
    {@const c = r.calibration}
    <h2>{t("report.calibration")}</h2>
    <p>
      {t("report.calibrationSample", {
        size: c.sampleSize,
        eligible: r.eligible,
        percent: Math.round(c.fraction * 10000) / 100,
        seed: c.seed,
        included: c.reference.included,
        excluded: c.reference.excluded,
      })}
      {#if !c.reference.complete}{t("report.calibrationIncomplete", { count: c.sampleSize - c.reference.decided })}{/if}
    </p>
    <p>
      {t("report.calibrationThresholds", {
        recall: f3(r.settings.recall),
        kappa: f3(r.settings.kappa),
        min: r.settings.min_included,
        margin: f3(r.settings.margin),
      })}
      {#if r.settings.require_ci}{t("report.calibrationCi")}{/if}
      {#if c.humans.kappa !== null}
        {t("report.calibrationHumans", { kappa: f3(c.humans.kappa), divergent: c.humans.divergent, compared: c.humans.compared })}
      {/if}
    </p>
    {#if c.configs.length > 0}
      <h3>{t("report.configsTested")}</h3>
      <table>
        <thead>
          <tr>
            <th>{t("report.col.name")}</th>
            <th>{t("report.col.model")}</th>
            <th>{t("report.col.template")}</th>
            <th>{t("report.col.temperature")}</th>
            <th>{t("report.col.reasoning")}</th>
            <th>{t("calibration.metric.recall")} (IC 95%)</th>
            <th>{t("calibration.metric.precision")} (IC 95%)</th>
            <th>{t("calibration.metric.kappa")} (IC 95%)</th>
            <th>{t("calibration.metric.accuracy")}</th>
            <th>{t("report.col.unparsed")}</th>
            <th>{t("report.col.cost")}</th>
            <th>{t("calibration.seal")}</th>
          </tr>
        </thead>
        <tbody>
          {#each c.configs as cfg (cfg.screening.uuid)}
            {@const m = cfg.evaluation.metrics}
            {@const i = cfg.evaluation.ci}
            <tr>
              <td>{cfg.screening.name}</td>
              <td>{cfg.screening.modelName ?? "—"}</td>
              <td>{cfg.screening.templateName ?? "—"}</td>
              <td>{cfg.screening.temperature ?? "—"}</td>
              <td>{cfg.screening.reasoningEffort ?? "—"}</td>
              <td>{m ? `${f3(m.recall)} (${ci(i?.recall)})` : "—"}</td>
              <td>{m ? `${f3(m.precision)} (${ci(i?.precision)})` : "—"}</td>
              <td>{m ? `${f3(m.kappa)} (${ci(i?.kappa)})` : "—"}</td>
              <td>{m ? f3(m.accuracy) : "—"}</td>
              <td>{cfg.evaluation.unparsed}</td>
              <td>{cfg.cost.toFixed(4)}</td>
              <td>{t(`calibration.seal.${cfg.evaluation.seal}` as MessageKey)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    {#if c.approval}
      {@const a = c.approval}
      <p>
        {t("report.calibrationApproved", {
          name: text(a.screening_name),
          model: text(a.model) || t("report.modelNotRecorded"),
          seal: sealText(text(a.seal)),
        })}{text(a.template) ? ` · ${t("report.col.template")}: ${text(a.template)}` : ""}{a.confirmed_borderline === true
          ? ` (${t("report.confirmedBorderline")})`
          : ""}{c.approvedBy ? ` · ${c.approvedBy}` : ""}{c.approvedAt ? ` · ${c.approvedAt.slice(0, 10)}` : ""}{(num(a.runs) ?? 1) > 1
          ? ` · ${t("report.runTimes", { count: num(a.runs) ?? 1 })}`
          : ""}.
      </p>
    {:else}
      <p class="muted">{t("report.calibrationNotApproved")}</p>
    {/if}
    <h3>{t("report.whoDecided")}</h3>
    <table>
      <thead><tr><th>{t("report.col.path")}</th><th>{t("report.col.studies")}</th></tr></thead>
      <tbody>
        <tr><td>{t("report.path.human")}</td><td>{r.paths.human}</td></tr>
        <tr><td>{t("report.path.aiIncluded")}</td><td>{r.paths.aiIncluded}</td></tr>
        <tr><td>{t("report.path.aiExcluded")}</td><td>{r.paths.aiExcluded}</td></tr>
        <tr><td>{t("report.path.reviewed")}</td><td>{r.paths.reviewed}</td></tr>
        <tr><td>{t("report.path.reviewPending")}</td><td>{r.paths.reviewPending}</td></tr>
        {#if r.paths.naBulk > 0}<tr><td>{t("report.path.naBulk")}</td><td>{r.paths.naBulk}</td></tr>{/if}
        <tr><td>{t("report.path.undecided")}</td><td>{r.paths.undecided}</td></tr>
      </tbody>
    </table>
    {#if c.consolidation}
      {@const k = c.consolidation}
      <p>
        {t("report.consolidation", {
          included: num(k.included) ?? 0,
          excluded: num(k.excluded) ?? 0,
          review: num(k.review) ?? 0,
          kept: num(k.kept_human) ?? 0,
        })}{c.consolidatedAt ? ` (${c.consolidatedAt.slice(0, 10)})` : ""}
      </p>
    {/if}
  {/if}

  {@render phaseSection("final", t("step.finalSelection"), t("report.noneDecided"))}

  <h2>{t("step.extraction")}</h2>
  {#if report.extractionFields.length > 0}
    <h3>{t("report.fields")}</h3>
    <table>
      <thead><tr><th>{t("list.code")}</th><th>{t("report.col.name")}</th><th>{t("fields.value")}</th><th>{t("report.col.note")}</th></tr></thead>
      <tbody>
        {#each report.extractionFields as f (f.uuid)}
          <tr><td class="code">{f.customId}</td><td>{f.name}</td><td>{f.value ?? "—"}</td><td>{f.note ?? "—"}</td></tr>
        {/each}
      </tbody>
    </table>
  {/if}
  {#if report.extractions.length > 0}
    <h3>{t("report.extractions")}</h3>
    <table>
      <thead>
        <tr>
          <th>{t("report.col.name")}</th>
          <th>{t("report.col.type")}</th>
          <th>{t("report.col.model")}</th>
          <th>{t("report.col.template")}</th>
          <th>{t("report.col.responsible")}</th>
          <th>{t("report.col.date")}</th>
          <th>{t("report.col.done")}</th>
        </tr>
      </thead>
      <tbody>
        {#each report.extractions as e (e.run.uuid)}
          <tr>
            <td>#{e.run.number} {e.run.name}</td>
            <td>{t(`screening.kind.${e.run.kind}` as MessageKey)}</td>
            <td>{e.run.modelName ?? e.run.modelId ?? "—"}</td>
            <td>{e.run.templateName ?? "—"}</td>
            <td>{e.run.reviewerName ?? "—"}</td>
            <td>{e.run.date.slice(0, 10) || "—"}</td>
            <td>{e.run.progress.done} / {e.run.progress.total}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#each report.extractions as e (e.run.uuid)}
      <h4>#{e.run.number} {e.run.name}</h4>
      {#if e.studies.length > 0}
        <table>
          <thead><tr><th>{t("studies.col.id")}</th><th>{t("studies.col.title")}</th><th>{t("report.col.status")}</th></tr></thead>
          <tbody>
            {#each e.studies as s, i (i)}
              <tr>
                <td class="code">{s.customId}</td>
                <td>{s.name}</td>
                <td><span class="badge {s.done ? 'in' : 'na'}">{s.done ? t("report.done") : t("report.pending")}</span></td>
              </tr>
            {/each}
          </tbody>
        </table>
      {:else}
        <p class="muted">{t("report.noFinalStudies")}</p>
      {/if}
    {/each}
  {:else}
    <p class="muted">{t("report.noExtractions")}</p>
  {/if}

  {#if report.quality}
    {@const q = report.quality}
    <h2>{t("step.qualityAssessment")}</h2>
    {#if q.questions.length > 0}
      <h3>{t("report.qualityQuestions")}</h3>
      <table>
        <thead>
          <tr><th>{t("list.code")}</th><th>{t("report.col.dimension")}</th><th>{t("report.col.question")}</th><th>{t("report.col.scores")}</th></tr>
        </thead>
        <tbody>
          {#each q.questions as question (question.uuid)}
            <tr>
              <td class="code">{question.customId}</td>
              <td>{question.dimension ?? "—"}</td>
              <td>{question.question}</td>
              <td>
                {#each question.options as [label, description], i (i)}
                  <div><strong>{label}</strong>{description ? ` - ${description}` : ""}</div>
                {/each}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p>{t("report.maxTotal", { total: score(q.maxTotal) })}</p>
    {:else}
      <p class="muted">{t("report.noQualityQuestions")}</p>
    {/if}
    {#if q.assessments.length > 0}
      <h3>{t("report.assessments")}</h3>
      <table>
        <thead>
          <tr>
            <th>{t("report.col.name")}</th>
            <th>{t("report.col.type")}</th>
            <th>{t("report.col.model")}</th>
            <th>{t("report.col.template")}</th>
            <th>{t("report.col.responsible")}</th>
            <th>{t("report.col.date")}</th>
            <th>{t("report.col.assessed")}</th>
          </tr>
        </thead>
        <tbody>
          {#each q.assessments as a, i (i)}
            <tr>
              <td>{a.name}</td>
              <td>{t(`screening.kind.${a.kind}` as MessageKey)}</td>
              <td>{a.model ?? "—"}</td>
              <td>{a.template ?? "—"}</td>
              <td>{a.reviewer ?? "—"}</td>
              <td>{a.date ?? "—"}</td>
              <td>{a.assessed} / {a.studies.length}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <h3>{t("report.qualityScores")}</h3>
      {#each q.assessments as a, i (i)}
        <h4>{a.name}</h4>
        {#if a.studies.length > 0}
          <table>
            <thead>
              <tr>
                <th>{t("studies.col.id")}</th>
                <th>{t("studies.col.title")}</th>
                {#each q.questions as question (question.uuid)}<th>{question.customId}</th>{/each}
                <th>{t("run.total")}</th>
              </tr>
            </thead>
            <tbody>
              {#each a.studies as s, j (j)}
                <tr>
                  <td class="code">{s.customId}</td>
                  <td>{s.name}</td>
                  {#each s.scores as v, k (k)}<td>{score(v)}</td>{/each}
                  <td>{s.assessed ? `${score(s.total)} / ${score(q.maxTotal)}` : "—"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <p class="muted">{t("report.noFinalStudies")}</p>
        {/if}
      {/each}
    {:else}
      <p class="muted">{t("report.noAssessments")}</p>
    {/if}
  {/if}

  <p class="muted">{t("report.totalStudies", { count: formatNumber(report.studies.length) })}</p>
</article>
