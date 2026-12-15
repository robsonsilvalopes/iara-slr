/**
 * Highlights, in the rendered article, the passages the AI quoted for each field (or question), one
 * color per field. Port of the web's partials/extraction-evidence.blade.php: the same
 * normalization, the same tolerant search, and the same size limit, so that both versions find the
 * same passages.
 */

// Distinct hues; with more fields than colors, they repeat (the legend tells them apart).
const PALETTE = [
  "#3b82f6",
  "#f97316",
  "#22c55e",
  "#a855f7",
  "#ef4444",
  "#14b8a6",
  "#ec4899",
  "#eab308",
  "#6366f1",
  "#84cc16",
  "#06b6d4",
  "#a16207",
];
/** Shorter normalized passages would match by chance. */
const MIN_LENGTH = 8;

export interface EvidenceField {
  id: string;
  label: string;
  color: string;
  quotes: string[];
}

export interface EvidenceResult {
  found: number;
  total: number;
}

export function colorFor(index: number): string {
  return PALETTE[index % PALETTE.length] ?? "#3b82f6";
}

// Only letters and digits, lowercase, without accents or ligatures: tolerates line breaks,
// hyphenation, Markdown symbols, and punctuation that differ between the quote and the text.
function normalizeChar(ch: string): string {
  return ch
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]/gu, "");
}

function normalize(text: string): string {
  let out = "";
  for (const ch of text) out += normalizeChar(ch);
  return out;
}

interface TextIndex {
  text: string;
  nodes: Text[];
  offsets: number[];
}

/** Normalized text of the article, with the text node and offset of each character. */
function buildIndex(root: HTMLElement): TextIndex {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const chars: string[] = [];
  const nodes: Text[] = [];
  const offsets: number[] = [];
  let node: Node | null;
  while ((node = walker.nextNode())) {
    const textNode = node as Text;
    const text = textNode.nodeValue ?? "";
    let offset = 0;
    for (const ch of text) {
      for (const c of normalizeChar(ch)) {
        chars.push(c);
        nodes.push(textNode);
        offsets.push(offset);
      }
      offset += ch.length;
    }
  }
  return { text: chars.join(""), nodes, offsets };
}

interface Hit {
  length: number;
  at: number;
}

// Longest start (or end) of the quote present in the text, by binary search: if a start of size k
// is in the text, all the shorter ones are too.
function longestPrefix(text: string, needle: string): Hit {
  let low = 0;
  let high = needle.length;
  let at = -1;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    const found = text.indexOf(needle.slice(0, mid));
    if (found >= 0) {
      low = mid;
      at = found;
    } else {
      high = mid - 1;
    }
  }
  return { length: low, at: low ? (at >= 0 ? at : text.indexOf(needle.slice(0, low))) : -1 };
}

function longestSuffix(text: string, needle: string, from: number): Hit {
  let low = 0;
  let high = needle.length;
  let at = -1;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    const found = text.indexOf(needle.slice(-mid), from);
    if (found >= 0) {
      low = mid;
      at = found;
    } else {
      high = mid - 1;
    }
  }
  return { length: low, at: low ? (at >= 0 ? at : text.indexOf(needle.slice(-low), from)) : -1 };
}

/** Normalized range [start, end] of a part of the quote, or null. */
function locatePart(text: string, needle: string): [number, number] | null {
  const exact = text.indexOf(needle);
  if (exact >= 0) return [exact, exact + needle.length - 1];
  // The quote was cut in the Markdown (a table or page break in the middle of the sentence) or
  // slightly rewritten: match its start and its end.
  const enough = Math.max(25, Math.ceil(needle.length * 0.5));
  const prefix = longestPrefix(text, needle);
  if (prefix.length >= 15) {
    const suffix = longestSuffix(text, needle, prefix.at + prefix.length);
    const end = suffix.at + suffix.length - 1;
    if (suffix.length >= 12 && end - prefix.at + 1 <= needle.length * 1.5) return [prefix.at, end];
    if (prefix.length >= enough) return [prefix.at, prefix.at + prefix.length - 1];
  }
  const suffix = longestSuffix(text, needle, 0);
  if (suffix.length >= enough) return [suffix.at, suffix.at + suffix.length - 1];
  return null;
}

/** Ranges of a quote; "..." splits it into parts searched separately. */
function locate(index: TextIndex, quote: string): [number, number][] {
  const ranges: [number, number][] = [];
  for (const part of quote.split(/\.{3,}|…/)) {
    const needle = normalize(part);
    if (needle.length < MIN_LENGTH) continue;
    const range = locatePart(index.text, needle);
    if (range) ranges.push(range);
  }
  return ranges;
}

/** Wraps the text between two normalized positions in <mark>s (one per text node). */
function wrap(root: HTMLElement, index: TextIndex, range: [number, number], field: EvidenceField, quote: number): number {
  const startNode = index.nodes[range[0]];
  const endNode = index.nodes[range[1]];
  const startOffset = index.offsets[range[0]];
  let endOffset = index.offsets[range[1]];
  if (!startNode || !endNode || startOffset === undefined || endOffset === undefined) return 0;
  const endText = endNode.nodeValue ?? "";
  endOffset += (endText.codePointAt(endOffset) ?? 0) > 0xffff ? 2 : 1;

  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  walker.currentNode = startNode;
  const textNodes: Text[] = [];
  let node: Node | null = startNode;
  while (node) {
    textNodes.push(node as Text);
    if (node === endNode) break;
    node = walker.nextNode();
  }

  let marks = 0;
  for (const textNode of textNodes) {
    let target = textNode;
    const value = textNode.nodeValue ?? "";
    const from = textNode === startNode ? startOffset : 0;
    const to = textNode === endNode ? endOffset : value.length;
    if (to <= from || !value.slice(from, to).trim()) continue;
    if (to < value.length) target.splitText(to);
    if (from > 0) target = target.splitText(from);
    const mark = document.createElement("mark");
    mark.className = "evidence-mark";
    mark.dataset.field = field.id;
    mark.dataset.quote = String(quote);
    mark.title = field.label;
    mark.style.setProperty("--evidence-color", field.color);
    target.parentNode?.insertBefore(mark, target);
    mark.appendChild(target);
    marks++;
  }
  return marks;
}

/** Marks the passages of each field; returns, per field, how many were found. */
export function highlight(article: HTMLElement, fields: EvidenceField[]): Record<string, EvidenceResult> {
  const results: Record<string, EvidenceResult> = {};
  for (const field of fields) {
    results[field.id] = { found: 0, total: field.quotes.length };
    field.quotes.forEach((quote, quoteIndex) => {
      // Rebuilt for each quote: wrapping splits the text nodes.
      const index = buildIndex(article);
      let marked = false;
      for (const range of locate(index, quote)) {
        if (wrap(article, index, range, field, quoteIndex) > 0) marked = true;
      }
      if (marked) results[field.id]!.found++;
    });
  }
  return results;
}

/**
 * Scrolls to a passage of the field: the requested one, or the next one on each call (`positions`
 * keeps the last). Returns false if the passage is not in the article.
 */
export function jump(
  article: HTMLElement,
  fieldId: string,
  positions: Record<string, number>,
  quoteIndex?: number,
): boolean {
  const marks = Array.from(article.querySelectorAll<HTMLElement>("mark.evidence-mark")).filter(
    (m) => m.dataset.field === fieldId,
  );
  if (!marks.length) return false;
  let target: HTMLElement | undefined;
  if (quoteIndex !== undefined) {
    target = marks.find((m) => m.dataset.quote === String(quoteIndex));
    if (!target) return false;
  } else {
    // One stop per passage, not per <mark> piece of it.
    const starts = marks.filter((m, i) => i === 0 || marks[i - 1]?.dataset.quote !== m.dataset.quote);
    positions[fieldId] = ((positions[fieldId] ?? -1) + 1) % starts.length;
    target = starts[positions[fieldId]];
  }
  if (!target) return false;
  const quote = target.dataset.quote;
  target.scrollIntoView({ behavior: "smooth", block: "center" });
  const passage = marks.filter((m) => m.dataset.quote === quote);
  passage.forEach((m) => m.classList.add("evidence-flash"));
  setTimeout(() => passage.forEach((m) => m.classList.remove("evidence-flash")), 1600);
  return true;
}
