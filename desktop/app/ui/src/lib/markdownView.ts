/**
 * Shows the Markdown extracted from the PDF as a readable document. The text comes from the article
 * and is not trusted: the nodes are created one by one with textContent, without innerHTML. Covers
 * what the PDF conversion produces: headings, paragraphs, lists, tables, code blocks, and emphasis.
 */

const HEADING = /^(#{1,6})\s+(.*)$/;
const BULLET = /^\s*[-*+]\s+(.*)$/;
const ORDERED = /^\s*\d+[.)]\s+(.*)$/;
const FENCE = /^\s*(```|~~~)/;
const TABLE_RULE = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/;
const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;

function isTableRow(line: string): boolean {
  return line.trim().startsWith("|") && line.trim().length > 1;
}

function cells(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|")) s = s.slice(0, -1);
  return s.split("|").map((c) => c.trim());
}

/** Inline emphasis and code: **bold**, *italic* / _italic_, and `code`. */
function appendInline(parent: Node, text: string) {
  const pattern = /(\*\*[^*]+\*\*|__[^_]+__|`[^`]+`|\*[^*\s][^*]*\*|<br\s*\/?>|<su[pb]>[^<]{1,40}<\/su[pb]>)/gi;
  let last = 0;
  for (const match of text.matchAll(pattern)) {
    const at = match.index ?? 0;
    if (at > last) parent.appendChild(document.createTextNode(text.slice(last, at)));
    const token = match[0];
    let el: HTMLElement;
    if (/^<br/i.test(token)) {
      el = document.createElement("br");
    } else if (/^<su[pb]>/i.test(token)) {
      // Notes and indices from the PDF: only the text, in an element created here.
      el = document.createElement(token.slice(1, 4).toLowerCase());
      el.textContent = token.slice(5, -6);
    } else if (token.startsWith("**") || token.startsWith("__")) {
      el = document.createElement("strong");
      el.textContent = token.slice(2, -2);
    } else if (token.startsWith("`")) {
      el = document.createElement("code");
      el.textContent = token.slice(1, -1);
    } else {
      el = document.createElement("em");
      el.textContent = token.slice(1, -1);
    }
    parent.appendChild(el);
    last = at + token.length;
  }
  if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)));
}

function block(tag: string, text: string): HTMLElement {
  const el = document.createElement(tag);
  appendInline(el, text);
  return el;
}

/** Builds the article document inside `root`, replacing whatever is there. */
export function renderMarkdown(root: HTMLElement, markdown: string) {
  root.replaceChildren();
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const lineAt = (n: number): string => lines[n] ?? "";
  let paragraph: string[] = [];

  const flush = () => {
    if (paragraph.length) root.appendChild(block("p", paragraph.join(" ")));
    paragraph = [];
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lineAt(i);

    if (line.trim() === "") {
      flush();
      continue;
    }

    if (FENCE.test(line)) {
      flush();
      const fence = line.trim().slice(0, 3);
      const body: string[] = [];
      i++;
      while (i < lines.length && !lineAt(i).trim().startsWith(fence)) body.push(lineAt(i++));
      const pre = document.createElement("pre");
      pre.textContent = body.join("\n");
      root.appendChild(pre);
      continue;
    }

    const heading = HEADING.exec(line);
    if (heading) {
      flush();
      root.appendChild(block(`h${(heading[1] ?? "").length}`, (heading[2] ?? "").replace(/\s+#+\s*$/, "")));
      continue;
    }

    if (RULE.test(line)) {
      flush();
      root.appendChild(document.createElement("hr"));
      continue;
    }

    if (isTableRow(line)) {
      flush();
      const rows: string[] = [];
      while (i < lines.length && isTableRow(lineAt(i))) rows.push(lineAt(i++));
      i--;
      const table = document.createElement("table");
      const body = document.createElement("tbody");
      const hasHeader = rows.length > 1 && TABLE_RULE.test(rows[1] ?? "");
      rows.forEach((row, n) => {
        if (hasHeader && n === 1) return;
        const tr = document.createElement("tr");
        for (const cell of cells(row)) tr.appendChild(block(hasHeader && n === 0 ? "th" : "td", cell));
        if (hasHeader && n === 0) {
          const head = document.createElement("thead");
          head.appendChild(tr);
          table.appendChild(head);
        } else {
          body.appendChild(tr);
        }
      });
      table.appendChild(body);
      root.appendChild(table);
      continue;
    }

    const bullet = BULLET.exec(line);
    const ordered = bullet ? null : ORDERED.exec(line);
    if (bullet || ordered) {
      flush();
      const list = document.createElement(bullet ? "ul" : "ol");
      const pattern = bullet ? BULLET : ORDERED;
      while (i < lines.length) {
        const item = pattern.exec(lineAt(i));
        if (!item) break;
        list.appendChild(block("li", item[1] ?? ""));
        i++;
      }
      i--;
      root.appendChild(list);
      continue;
    }

    paragraph.push(line.trim());
  }
  flush();
}
