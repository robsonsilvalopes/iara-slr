import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { MarkdownStatus } from "./types";

/** Acompanha a extração do texto dos PDFs, feita em segundo plano. */
export function onMarkdownStatus(handler: (status: MarkdownStatus) => void): Promise<UnlistenFn> {
  return listen<MarkdownStatus>("markdown-status", (event) => handler(event.payload));
}
