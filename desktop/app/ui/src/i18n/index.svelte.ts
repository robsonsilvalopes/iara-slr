import { en } from "./en";
import { ptBR, type MessageKey } from "./pt-BR";
import { isCommandError } from "../lib/api";

export type Language = "pt-BR" | "en";

const dictionaries: Record<Language, Record<MessageKey, string>> = { "pt-BR": ptBR, en };

function systemLanguage(): Language {
  return navigator.language.toLowerCase().startsWith("pt") ? "pt-BR" : "en";
}

const locale = $state<{ current: Language }>({ current: systemLanguage() });

/** `null` segue o idioma do sistema. */
export function setLanguage(language: string | null): void {
  locale.current = language === "pt-BR" || language === "en" ? language : systemLanguage();
  document.documentElement.lang = locale.current;
}

export function language(): Language {
  return locale.current;
}

export function t(key: MessageKey, params: Record<string, string | number> = {}): string {
  const text = dictionaries[locale.current][key] ?? key;
  return text.replace(/\{(\w+)\}/g, (_, name: string) => String(params[name] ?? `{${name}}`));
}

/** Mensagem traduzida de um erro vindo de um comando. */
export function errorText(err: unknown): string {
  if (isCommandError(err)) {
    const key = `error.${err.code}` as MessageKey;
    return key in ptBR ? t(key, { detail: err.message }) : err.message;
  }
  return err instanceof Error ? err.message : String(err ?? t("error.unknown"));
}

export function formatDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(locale.current, { dateStyle: "medium", timeStyle: "short" });
}
