import { t } from "../i18n/index.svelte";
import type { MessageKey } from "../i18n/pt-BR";
import type { Study } from "./types";

/** Why the article (the PDF's Markdown) cannot be shown, or null if the text exists. */
export function articleMissing(study: Pick<Study, "mdPath" | "markdownError">): string | null {
  if (study.mdPath) return null;
  return study.markdownError ? t(`markdown.error.${study.markdownError}` as MessageKey) : t("final.articlePending");
}
