<script lang="ts">
  import { t } from "../i18n/index.svelte";
  import type { SankeyNumbers } from "./types";

  /**
   * Flow of the studies through the phases (the Sankey of the web's project page): from each phase,
   * the green band goes on to the next one and the red one ends in the excluded studies. Fixed
   * colors: the drawing also goes to print and to the HTML report.
   */
  let { numbers }: { numbers: SankeyNumbers } = $props();

  const W = 940;
  const H = 360;
  const PAD = 16;
  const GAP = 26;
  const NODE = 16;
  const XS = [20, 250, 480, 710];
  const GREEN = "#10b981";
  const RED = "#ef4444";
  const INDIGO = "#6366f1";
  const GRAY = "#9ca3af";

  interface Node {
    x: number;
    y: number;
    h: number;
    color: string;
    label: string;
    value: number;
  }

  interface Band {
    d: string;
    color: string;
  }

  const layout = $derived.by(() => {
    const n = numbers;
    const scale = (H - 2 * PAD - 2 * GAP) / Math.max(n.total, 1);
    const size = (v: number) => Math.max(v * scale, v > 0 ? 3 : 0);
    const columns = [
      { main: n.passedToInitial, out: n.duplicatesExcluded, label: t("sankey.afterDuplicates"), outLabel: t("sankey.duplicatesExcluded") },
      { main: n.passedToFinal, out: n.initialExcluded, label: t("sankey.initialIncluded"), outLabel: t("sankey.initialExcluded") },
      { main: n.passedToExtraction, out: n.finalExcluded, label: t("sankey.finalIncluded"), outLabel: t("sankey.finalExcluded") },
    ];
    const nodes: Node[] = [{ x: XS[0] ?? 0, y: PAD, h: size(n.total), color: INDIGO, label: t("sankey.total"), value: n.total }];
    const bands: Band[] = [];
    let source = nodes[0]!;
    columns.forEach((c, i) => {
      const x = XS[i + 1] ?? 0;
      const main: Node = { x, y: PAD, h: size(c.main), color: GREEN, label: c.label, value: c.main };
      const out: Node = { x, y: PAD + main.h + GAP, h: size(c.out), color: RED, label: c.outLabel, value: c.out };
      // What has no decision yet in this phase.
      const rest = Math.max(source.value - c.main - c.out, 0);
      const pending: Node = { x, y: out.y + out.h + GAP, h: size(rest), color: GRAY, label: t("sankey.pending"), value: rest };
      const sx = source.x + NODE;
      bands.push({ d: band(sx, source.y, x, main.y, main.h), color: GREEN });
      bands.push({ d: band(sx, source.y + main.h, x, out.y, out.h), color: RED });
      bands.push({ d: band(sx, source.y + main.h + out.h, x, pending.y, pending.h), color: GRAY });
      nodes.push(main, out);
      if (rest > 0) nodes.push(pending);
      source = main;
    });
    return { nodes, bands };
  });

  /** Curved band of height `h` between two points. */
  function band(sx: number, sy: number, tx: number, ty: number, h: number): string {
    if (h <= 0) return "";
    const mx = (sx + tx) / 2;
    return `M${sx},${sy} C${mx},${sy} ${mx},${ty} ${tx},${ty} L${tx},${ty + h} C${mx},${ty + h} ${mx},${sy + h} ${sx},${sy + h} Z`;
  }
</script>

{#if numbers.total === 0}
  <p class="empty">{t("sankey.empty")}</p>
{:else}
  <svg class="sankey" viewBox="0 0 {W} {H}" role="img" aria-label={t("sankey.title")}>
    {#each layout.bands as b, i (i)}
      {#if b.d}<path d={b.d} fill={b.color} fill-opacity="0.35" />{/if}
    {/each}
    {#each layout.nodes as node, i (i)}
      {#if node.h > 0}
        <rect x={node.x} y={node.y} width={NODE} height={node.h} fill={node.color} stroke="#1f2937" stroke-width="0.5" />
      {/if}
      <text
        x={node.x + NODE + 6}
        y={node.y + Math.max(node.h, 0) / 2 + 4}
        text-anchor="start"
        font-family="Arial, Helvetica, sans-serif"
        font-size="12"
        fill="#1f2937"
      >{node.label} ({node.value})</text>
    {/each}
  </svg>
{/if}

<style>
  .sankey {
    display: block;
    width: 100%;
    max-width: 940px;
    height: auto;
    background: #fff;
  }
</style>
