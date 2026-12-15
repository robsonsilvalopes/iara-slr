import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { MarkdownStatus } from "./types";

/** Follows the extraction of the PDF texts, done in the background. */
export function onMarkdownStatus(handler: (status: MarkdownStatus) => void): Promise<UnlistenFn> {
  return listen<MarkdownStatus>("markdown-status", (event) => handler(event.payload));
}
