import { language } from "../i18n/index.svelte";

/** Preço em dólares por milhão de tokens: "$2.50/M", "grátis" fica com quem chama. */
export function formatPrice(perMillion: number | null): string {
  if (perMillion === null) return "—";
  const digits = perMillion > 0 && perMillion < 0.1 ? 3 : 2;
  return `$${perMillion.toFixed(digits)}/M`;
}

/** Tamanho do contexto: 128K, 1M. */
export function formatContext(tokens: number | null): string {
  if (!tokens) return "—";
  if (tokens >= 1_000_000) return `${+(tokens / 1_000_000).toFixed(1)}M`;
  if (tokens >= 1_000) return `${Math.round(tokens / 1_000)}K`;
  return String(tokens);
}

export function formatBytes(bytes: number | null): string {
  if (bytes === null) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toLocaleString(language(), { maximumFractionDigits: 1 })} ${units[unit]}`;
}

export function formatNumber(n: number | null): string {
  return n === null ? "—" : n.toLocaleString(language());
}

/** Custo em dólares com casas suficientes para centavos de centavo. */
export function formatCost(dollars: number | null): string {
  if (dollars === null) return "—";
  if (dollars === 0) return "$0";
  return `$${dollars.toLocaleString("en", { maximumSignificantDigits: 3, maximumFractionDigits: 8 })}`;
}
