<script lang="ts">
  import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";
  import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";

  /** pdf.js is large: it is only loaded when the PDF tab opens for the first time. */
  let library: Promise<typeof import("pdfjs-dist")> | null = null;
  function pdfjs() {
    library ??= import("pdfjs-dist").then((m) => {
      m.GlobalWorkerOptions.workerSrc = workerUrl;
      return m;
    });
    return library;
  }

  interface Props {
    /** Study whose PDF is shown. */
    study: string;
  }

  let { study }: Props = $props();

  let doc = $state<PDFDocumentProxy | null>(null);
  let pages = $state(0);
  let loading = $state(true);
  let error = $state<string | null>(null);
  /** 1 = panel width. */
  let zoom = $state(1);
  let width = $state(0);
  let container: HTMLDivElement;

  // Opens the study's PDF (the bytes come from the backend; none of the PDF's scripts or forms
  // run).
  $effect(() => {
    const uuid = study;
    let cancelled = false;
    let task: PDFDocumentLoadingTask | null = null;
    loading = true;
    error = null;
    doc = null;
    pages = 0;
    Promise.all([api.studyPdfBytes(uuid), pdfjs()])
      .then(([buffer, lib]) => {
        if (cancelled) return null;
        task = lib.getDocument({ data: new Uint8Array(buffer), enableXfa: false });
        return task.promise;
      })
      .then((d) => {
        if (!d || cancelled) return;
        doc = d;
        pages = d.numPages;
        container?.scrollTo({ top: 0 });
      })
      .catch((err) => {
        if (!cancelled) error = errorText(err);
      })
      .finally(() => {
        if (!cancelled) loading = false;
      });
    return () => {
      cancelled = true;
      void task?.destroy();
    };
  });

  /** Draws the page when it enters the screen (and again when the width or zoom changes). */
  function page(canvas: HTMLCanvasElement, args: { n: number; width: number; zoom: number; doc: PDFDocumentProxy }) {
    let current = args;
    let drawn = "";
    let task: { cancel: () => void } | null = null;
    let visible = false;

    async function draw() {
      const key = `${current.width}:${current.zoom}`;
      if (!visible || drawn === key || current.width <= 0) return;
      drawn = key;
      task?.cancel();
      try {
        const p = await current.doc.getPage(current.n);
        const base = p.getViewport({ scale: 1 });
        const scale = ((current.width - 24) / base.width) * current.zoom;
        const viewport = p.getViewport({ scale: scale * (window.devicePixelRatio || 1) });
        canvas.width = Math.floor(viewport.width);
        canvas.height = Math.floor(viewport.height);
        canvas.style.width = `${Math.floor(viewport.width / (window.devicePixelRatio || 1))}px`;
        canvas.style.height = `${Math.floor(viewport.height / (window.devicePixelRatio || 1))}px`;
        const render = p.render({ canvas, viewport });
        task = render;
        await render.promise;
      } catch (err) {
        // A canceled rendering (scroll or zoom) is not an error.
        if ((err as { name?: string })?.name !== "RenderingCancelledException") drawn = "";
      }
    }

    // Before being drawn, the page takes the approximate size (A4) so that the scroll does not
    // jump.
    const placeholder = () => {
      if (drawn) return;
      const w = Math.max(0, (current.width - 24) * current.zoom);
      canvas.style.width = `${w}px`;
      canvas.style.height = `${w * 1.414}px`;
    };
    placeholder();

    const observer = new IntersectionObserver(
      (entries) => {
        visible = entries.some((e) => e.isIntersecting);
        void draw();
      },
      { rootMargin: "600px 0px" },
    );
    observer.observe(canvas);

    return {
      update(next: typeof args) {
        current = next;
        placeholder();
        void draw();
      },
      destroy() {
        task?.cancel();
        observer.disconnect();
      },
    };
  }
</script>

<div class="viewer">
  <div class="toolbar">
    <button class="btn" onclick={() => (zoom = Math.max(0.5, zoom - 0.25))} disabled={!doc} aria-label={t("final.zoomOut")}>−</button>
    <span class="muted">{Math.round(zoom * 100)}%</span>
    <button class="btn" onclick={() => (zoom = Math.min(3, zoom + 0.25))} disabled={!doc} aria-label={t("final.zoomIn")}>+</button>
    <button class="btn link" onclick={() => (zoom = 1)} disabled={!doc || zoom === 1}>{t("final.fitWidth")}</button>
    {#if pages > 0}<span class="muted pages">{t("final.pages", { count: pages })}</span>{/if}
  </div>
  <div class="pages-wrap" bind:this={container} bind:clientWidth={width}>
    {#if loading}
      <p class="muted center">{t("common.loading")}</p>
    {:else if error}
      <p class="error center" role="alert">{error}</p>
    {:else if doc}
      {#each { length: pages } as _, i (i)}
        <canvas use:page={{ n: i + 1, width, zoom, doc }} aria-label={t("final.page", { n: i + 1 })}></canvas>
      {/each}
    {/if}
  </div>
</div>

<style>
  .viewer {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface-2);
  }

  .toolbar {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }

  .toolbar .btn {
    padding: 0.15rem 0.6rem;
  }

  .pages {
    margin-left: auto;
  }

  .pages-wrap {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
  }

  canvas {
    background: white;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.25);
    flex: none;
  }

  .center {
    margin: 2rem auto;
  }
</style>
