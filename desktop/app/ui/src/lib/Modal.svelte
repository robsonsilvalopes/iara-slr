<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
    footer: Snippet;
    /** Maximum width in px (default 560). */
    width?: number;
  }

  let { title, onclose, children, footer, width = 560 }: Props = $props();
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
  });
</script>

<dialog
  bind:this={dialog}
  aria-label={title}
  style:--modal-width="{width}px"
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
>
  <header><h2>{title}</h2></header>
  <div class="body">{@render children()}</div>
  <footer>{@render footer()}</footer>
</dialog>

<style>
  dialog {
    width: min(var(--modal-width), calc(100vw - 2rem));
    max-height: calc(100vh - 2rem);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
  }

  dialog[open] {
    display: flex;
    flex-direction: column;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 35%);
  }

  header,
  .body,
  footer {
    padding: 1rem 1.25rem;
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  .body {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    border-top: 1px solid var(--border);
  }
</style>
