<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    onclose: () => void;
    children: Snippet;
    footer: Snippet;
  }

  let { title, onclose, children, footer }: Props = $props();
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
  });
</script>

<dialog
  bind:this={dialog}
  aria-label={title}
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
    width: min(560px, calc(100vw - 2rem));
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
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
