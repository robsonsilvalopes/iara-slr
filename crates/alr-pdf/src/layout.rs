//! De caracteres posicionados a Markdown: linhas, colunas, parágrafos, títulos e tabelas simples.
//!
//! Não depende do PDFium: recebe as páginas como listas de [`Glyph`], o que permite testar cada
//! regra com páginas montadas à mão.

/// Um caractere da página, em pontos, com a origem no canto superior esquerdo.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
    /// Linha de base (cresce para baixo, como `top`).
    pub baseline: f32,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
}

impl Glyph {
    /// Um espaço: só marca a separação entre palavras, a posição não conta.
    pub fn space() -> Self {
        Self {
            ch: ' ',
            x0: 0.0,
            x1: 0.0,
            top: 0.0,
            bottom: 0.0,
            baseline: 0.0,
            size: 0.0,
            bold: false,
            italic: false,
        }
    }
}

/// Uma página, com os caracteres na ordem em que aparecem no PDF.
#[derive(Debug, Clone, Default)]
pub struct PageGlyphs {
    pub width: f32,
    pub height: f32,
    pub glyphs: Vec<Glyph>,
}

/// Abaixo disso (letras e números por página, em média) o PDF é tratado como imagem.
const MIN_ALNUM_PER_PAGE: usize = 100;
/// Distância horizontal, em tamanhos de fonte, que separa dois trechos na mesma linha.
const SPAN_GAP: f32 = 1.2;
/// Faixa do topo e da base da página onde ficam cabeçalhos, rodapés e números de página.
const MARGIN_BAND: f32 = 0.09;

/// O PDF não tem texto suficiente (escaneado ou só imagens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoText;

/// Markdown das páginas, ou [`NoText`] quando quase não há texto.
pub fn markdown(pages: &[PageGlyphs]) -> Result<String, NoText> {
    let alnum: usize = pages
        .iter()
        .flat_map(|p| &p.glyphs)
        .filter(|g| g.ch.is_alphanumeric())
        .count();
    if pages.is_empty() || alnum < MIN_ALNUM_PER_PAGE * pages.len() {
        return Err(NoText);
    }

    let mut spans: Vec<Vec<Span>> = pages.iter().map(spans_of).collect();
    remove_margins(pages, &mut spans);
    remove_line_numbers(pages, &mut spans);
    remove_repeated_lines(&mut spans);
    let body = body_size(&spans);

    let mut blocks: Vec<Block> = Vec::new();
    for (page, page_spans) in pages.iter().zip(spans) {
        for flow in flows(page, page_spans) {
            let rows = rows_of(flow);
            for block in blocks_of(&rows, body) {
                push_block(&mut blocks, block);
            }
        }
    }
    let levels = heading_levels(&blocks, body);

    let mut out = String::new();
    for block in &blocks {
        let text = render(block, body, &levels);
        if text.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(text.trim_end());
    }
    out.push('\n');
    Ok(out)
}

// ------------------------------------------------------------------ trechos (spans)

/// Um caractere já dentro de um trecho.
#[derive(Debug, Clone, Copy)]
struct Ch {
    ch: char,
    bold: bool,
    italic: bool,
    sup: bool,
}

/// Uma sequência de caracteres na mesma linha, sem grandes vãos.
#[derive(Debug, Clone)]
struct Span {
    x0: f32,
    x1: f32,
    top: f32,
    bottom: f32,
    baseline: f32,
    size: f32,
    chars: Vec<Ch>,
}

impl Span {
    fn new(g: &Glyph) -> Self {
        Self {
            x0: g.x0,
            x1: g.x1,
            top: g.top,
            bottom: g.bottom,
            baseline: g.baseline,
            size: g.size,
            chars: Vec::new(),
        }
    }

    fn text(&self) -> String {
        self.chars.iter().map(|c| c.ch).collect()
    }

    fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    fn center_y(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

fn ligature(ch: char) -> Option<&'static str> {
    Some(match ch {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        _ => return None,
    })
}

fn spans_of(page: &PageGlyphs) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut glyphs: Vec<Vec<&Glyph>> = Vec::new();
    let mut pending_space = false;
    for g in &page.glyphs {
        if g.ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        // Fora da folha não aparece (texto de figuras recortadas, páginas embutidas).
        let (cx, cy) = ((g.x0 + g.x1) / 2.0, (g.top + g.bottom) / 2.0);
        if cx < 0.0 || cx > page.width || cy < 0.0 || cy > page.height {
            continue;
        }
        if let (Some(cur), Some(list)) = (spans.last_mut(), glyphs.last_mut()) {
            let size = cur.size.max(g.size).max(1.0);
            let same_line = (g.baseline - cur.baseline).abs() < 0.6 * size
                || (g.size < 0.85 * cur.size && g.bottom > cur.top && g.top < cur.bottom);
            let gap = g.x0 - cur.x1;
            // Ligaduras ("ﬁ" lido como "f" + "i") dão dois caracteres na mesma caixa: o segundo
            // sobrepõe o primeiro, mas não volta para trás dele.
            let last_x0 = list
                .iter()
                .rev()
                .find(|l| l.ch != ' ')
                .map_or(cur.x0, |l| l.x0);
            let forward = gap > -0.5 * size || g.x0 >= last_x0 - 0.1 * size;
            let other_size = (g.size - cur.size).abs() > 0.15 * size
                && !(g.size < 0.85 * cur.size && gap < 0.3 * size);
            // Letra capitular ao lado do texto: tamanhos muito diferentes não se juntam.
            let cap_size = g.size.max(cur.size) >= 1.8 * g.size.min(cur.size).max(0.1);
            if same_line
                && forward
                && gap < SPAN_GAP * size
                && !cap_size
                && !(other_size && gap > 0.5 * g.size.min(cur.size))
            {
                if pending_space || gap > 0.2 * size {
                    list.push(&SPACE);
                }
                list.push(g);
                cur.x1 = cur.x1.max(g.x1);
                cur.top = cur.top.min(g.top);
                cur.bottom = cur.bottom.max(g.bottom);
                if g.size > cur.size {
                    cur.size = g.size;
                    cur.baseline = g.baseline;
                }
                pending_space = false;
                continue;
            }
        }
        spans.push(Span::new(g));
        glyphs.push(vec![g]);
        pending_space = false;
    }
    for (span, list) in spans.iter_mut().zip(glyphs) {
        // A base do trecho é a da fonte maior: marcas de nota e de afiliação ficam acima dela.
        for g in list {
            let sup = g.ch != ' '
                && g.size < 0.85 * span.size
                && g.baseline < span.baseline - 0.15 * span.size;
            let (bold, italic) = (g.bold, g.italic);
            match ligature(g.ch) {
                Some(s) => span.chars.extend(s.chars().map(|ch| Ch {
                    ch,
                    bold,
                    italic,
                    sup,
                })),
                None => span.chars.push(Ch {
                    ch: g.ch,
                    bold,
                    italic,
                    sup,
                }),
            }
        }
    }
    join_drop_caps(&mut spans);
    spans
}

/// Letra capitular: uma letra grande e solta, à esquerda do começo do parágrafo, volta para ele.
fn join_drop_caps(spans: &mut Vec<Span>) {
    let mut k = 0;
    while k + 1 < spans.len() {
        let (cap, next) = (&spans[k], &spans[k + 1]);
        let is_cap = cap.chars.len() == 1
            && cap.chars[0].ch.is_alphabetic()
            && cap.size >= 1.8 * next.size
            && next.x0 >= cap.x1 - 1.0
            && next.x0 <= cap.x1 + 2.0 * next.size
            && next.baseline >= cap.top
            && next.baseline <= cap.bottom + next.size;
        if is_cap {
            let letter = Ch {
                sup: false,
                ..cap.chars[0]
            };
            let x0 = cap.x0;
            spans.remove(k);
            spans[k].chars.insert(0, letter);
            spans[k].x0 = x0;
            continue;
        }
        k += 1;
    }
}

static SPACE: Glyph = Glyph {
    ch: ' ',
    x0: 0.0,
    x1: 0.0,
    top: 0.0,
    bottom: 0.0,
    baseline: 0.0,
    size: 0.0,
    bold: false,
    italic: false,
};

// ------------------------------------------------------------------ cabeçalhos e rodapés

/// O texto sem números nem espaços, para reconhecer o mesmo cabeçalho em páginas diferentes.
fn signature(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect()
}

fn in_margin(page: &PageGlyphs, span: &Span) -> bool {
    span.bottom < page.height * MARGIN_BAND || span.top > page.height * (1.0 - MARGIN_BAND)
}

fn is_page_number(text: &str) -> bool {
    let t = text.trim();
    let lower = t.to_lowercase();
    let rest = lower
        .strip_prefix("page")
        .or_else(|| lower.strip_prefix("página"))
        .or_else(|| lower.strip_prefix("pág."))
        .unwrap_or(&lower);
    !t.is_empty()
        && rest
            .split(|c: char| c.is_whitespace() || c == '/' || c == '|')
            .filter(|w| !w.is_empty() && *w != "of" && *w != "de")
            .all(|w| w.chars().all(|c| c.is_ascii_digit()))
}

/// Tira números de página e o que se repete nas margens (nome da revista, título curto, licença).
fn remove_margins(pages: &[PageGlyphs], spans: &mut [Vec<Span>]) {
    use std::collections::HashMap;
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (page, list) in pages.iter().zip(spans.iter()) {
        let mut on_page: Vec<String> = list
            .iter()
            .filter(|s| in_margin(page, s))
            .map(|s| signature(&s.text()))
            .filter(|s| s.len() >= 3)
            .collect();
        on_page.sort();
        on_page.dedup();
        for sig in on_page {
            *seen.entry(sig).or_default() += 1;
        }
    }
    let repeated = |sig: &str| {
        pages.len() >= 3
            && seen
                .get(sig)
                .is_some_and(|&n| n >= 3.max((pages.len() * 2).div_ceil(5)))
    };
    for (page, list) in pages.iter().zip(spans.iter_mut()) {
        list.retain(|s| {
            if !in_margin(page, s) {
                return true;
            }
            let text = s.text();
            !(is_page_number(&text) || repeated(&signature(&text)))
        });
    }
}

/// Numeração de linhas de manuscritos: números soltos numa margem lateral, em muitas linhas.
fn remove_line_numbers(pages: &[PageGlyphs], spans: &mut [Vec<Span>]) {
    for (page, list) in pages.iter().zip(spans.iter_mut()) {
        let is_number = |s: &Span| {
            let t = s.text();
            let t = t.trim();
            (1..=4).contains(&t.len())
                && t.chars().all(|c| c.is_ascii_digit())
                && (s.x1 < page.width * 0.2 || s.x0 > page.width * 0.8)
        };
        if list.iter().filter(|s| is_number(s)).count() >= 8 {
            list.retain(|s| !is_number(s));
        }
    }
}

/// Uma linha longa igual a outra de uma página anterior é cópia (página antiga embutida numa
/// figura, por exemplo): fica só a primeira.
fn remove_repeated_lines(spans: &mut [Vec<Span>]) {
    use std::collections::HashSet;
    let mut earlier: HashSet<String> = HashSet::new();
    for list in spans.iter_mut() {
        let mut here: Vec<String> = Vec::new();
        list.retain(|s| {
            let sig = signature(&s.text());
            if sig.len() < 40 {
                return true;
            }
            let keep = !earlier.contains(&sig);
            here.push(sig);
            keep
        });
        earlier.extend(here);
    }
}

/// O tamanho de fonte do corpo do texto: o que tem mais caracteres.
fn body_size(spans: &[Vec<Span>]) -> f32 {
    use std::collections::HashMap;
    let mut count: HashMap<i32, usize> = HashMap::new();
    for s in spans.iter().flatten() {
        let n = s.chars.iter().filter(|c| c.ch.is_alphanumeric()).count();
        *count.entry((s.size * 2.0).round() as i32).or_default() += n;
    }
    count
        .into_iter()
        .max_by_key(|&(size, n)| (n, -size))
        .map_or(10.0, |(size, _)| size as f32 / 2.0)
}

// ------------------------------------------------------------------ colunas e ordem de leitura

fn median(mut values: Vec<f32>) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// A posição da divisão entre duas colunas, se a página tiver duas.
fn gutter(page: &PageGlyphs, spans: &[Span]) -> Option<f32> {
    if spans.len() < 10 {
        return None;
    }
    let w = page.width;
    let crossing = |x: f32| {
        spans
            .iter()
            .filter(|s| s.x0 < x - 1.0 && s.x1 > x + 1.0)
            .count()
    };
    // Uma coluna tem linhas de texto corrido; uma tabela ou figura no meio não muda isso.
    let column = |side: &[&Span]| {
        let lines = side.iter().filter(|s| s.width() >= 0.25 * w).count();
        lines >= 3 && lines * 5 >= side.len()
    };
    // Barra lateral (datas, editor, licença): trechos estreitos ao lado de uma coluna de texto.
    let sidebar = |side: &[&Span]| side.len() >= 2 && side.iter().all(|s| s.width() < 0.3 * w);
    let valid = |x: f32, n: usize| {
        let left: Vec<&Span> = spans.iter().filter(|s| s.x1 <= x + 1.0).collect();
        let right: Vec<&Span> = spans.iter().filter(|s| s.x0 >= x - 1.0).collect();
        let centered = x >= w * 0.3 && x <= w * 0.7;
        (centered && column(&left) && column(&right))
            || (n * 10 <= spans.len()
                && ((sidebar(&left) && column(&right)) || (column(&left) && sidebar(&right))))
    };
    // Candidatas do vão mais limpo para o menos limpo (e, no empate, a mais central): uma barra
    // lateral estreita também deixa um vão, mas não passa como coluna.
    let mut candidates: Vec<(usize, f32)> = Vec::new();
    let mut x = (w * 0.15).round();
    while x <= w * 0.85 {
        candidates.push((crossing(x), x));
        x += 1.0;
    }
    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then((a.1 - w / 2.0).abs().total_cmp(&(b.1 - w / 2.0).abs()))
    });
    candidates
        .into_iter()
        // Título, resumo e quadros de largura total podem ser boa parte da primeira página.
        .take_while(|&(n, _)| n * 4 < spans.len() * 3)
        .find(|&(n, x)| valid(x, n))
        .map(|(_, x)| x)
}

/// De cima para baixo e, na mesma linha, da esquerda para a direita.
fn sort_reading(spans: &mut [Span]) {
    spans.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    let mut start = 0;
    while start < spans.len() {
        let first = &spans[start];
        let limit = first.baseline + 0.5 * first.size.max(1.0);
        let end = start
            + spans[start..]
                .iter()
                .take_while(|s| s.baseline <= limit)
                .count();
        spans[start..end].sort_by(|a, b| a.x0.total_cmp(&b.x0));
        start = end;
    }
}

/// Os trechos da página em ordem de leitura, divididos em fluxos (uma coluna, ou a largura toda).
fn flows(page: &PageGlyphs, spans: Vec<Span>) -> Vec<Vec<Span>> {
    let Some(x) = gutter(page, &spans) else {
        let mut all = spans;
        sort_reading(&mut all);
        return vec![all];
    };
    let (full, cols): (Vec<Span>, Vec<Span>) = spans
        .into_iter()
        .partition(|s| s.x0 < x - 1.0 && s.x1 > x + 1.0);
    let mut full = full;
    sort_reading(&mut full);
    // Um trecho de coluna pertence ao segmento entre os trechos de largura total acima e abaixo.
    let segment = |s: &Span| full.iter().filter(|f| f.center_y() < s.center_y()).count();
    let mut segments: Vec<(Vec<Span>, Vec<Span>)> = vec![(Vec::new(), Vec::new()); full.len() + 1];
    for s in cols {
        let i = segment(&s);
        if s.x1 <= x + 1.0 {
            segments[i].0.push(s);
        } else {
            segments[i].1.push(s);
        }
    }
    let mut out: Vec<Vec<Span>> = Vec::new();
    let mut full_iter = full.into_iter();
    for (mut left, mut right) in segments {
        for side in [&mut left, &mut right] {
            if !side.is_empty() {
                sort_reading(side);
                out.push(std::mem::take(side));
            }
        }
        if let Some(f) = full_iter.next() {
            match out.last_mut() {
                Some(last)
                    if last
                        .last()
                        .is_some_and(|l| l.x0 < x - 1.0 && l.x1 > x + 1.0) =>
                {
                    last.push(f)
                }
                _ => out.push(vec![f]),
            }
        }
    }
    out
}

// ------------------------------------------------------------------ linhas

/// Uma linha: um ou mais trechos com a mesma base. Mais de um trecho = células de tabela.
#[derive(Debug, Clone)]
struct Row {
    cells: Vec<Span>,
    x0: f32,
    x1: f32,
    baseline: f32,
    size: f32,
    /// Primeira linha de um novo fluxo (outra coluna ou página).
    flow_start: bool,
    /// Margem esquerda e direita do fluxo, para reconhecer recuo e fim de parágrafo.
    left: f32,
    right: f32,
}

fn rows_of(flow: Vec<Span>) -> Vec<Row> {
    let left = flow.iter().map(|s| s.x0).fold(f32::INFINITY, f32::min);
    let right = flow.iter().map(|s| s.x1).fold(f32::NEG_INFINITY, f32::max);
    let mut rows: Vec<Row> = Vec::new();
    for s in flow {
        if let Some(row) = rows.last_mut() {
            let same = (s.baseline - row.baseline).abs() < 0.5 * row.size.max(s.size)
                && s.x0 >= row.x1 - 1.0;
            if same {
                row.x1 = row.x1.max(s.x1);
                row.size = row.size.max(s.size);
                row.cells.push(s);
                continue;
            }
        }
        rows.push(Row {
            x0: s.x0,
            x1: s.x1,
            baseline: s.baseline,
            size: s.size,
            cells: vec![s],
            flow_start: rows.is_empty(),
            left,
            right,
        });
    }
    rows
}

// ------------------------------------------------------------------ blocos

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Style {
    bold: bool,
    italic: bool,
    sup: bool,
}

#[derive(Debug, Clone)]
struct Run {
    text: String,
    style: Style,
}

#[derive(Debug, Clone)]
enum Block {
    Para {
        runs: Vec<Run>,
        size: f32,
        lines: usize,
        list_item: bool,
    },
    Table(Vec<Vec<String>>),
}

const BULLETS: &[char] = &[
    '•', '●', '◦', '▪', '■', '▸', '►', '‣', '∙', '·', '–', '—', '-', '*',
];

fn starts_with_bullet(text: &str) -> bool {
    let mut it = text.chars();
    matches!((it.next(), it.next()), (Some(b), Some(' ')) if BULLETS.contains(&b))
}

fn row_text(row: &Row) -> String {
    row.cells
        .iter()
        .map(Span::text)
        .collect::<Vec<_>>()
        .join(" ")
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end()
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | ':' | ';'))
}

fn starts_lowercase(text: &str) -> bool {
    text.trim_start()
        .chars()
        .next()
        .is_some_and(char::is_lowercase)
}

fn all_letters(row: &Row, test: impl Fn(&Ch) -> bool) -> bool {
    let mut letters = row
        .cells
        .iter()
        .flat_map(|s| &s.chars)
        .filter(|c| c.ch.is_alphabetic() && !c.sup)
        .peekable();
    letters.peek().is_some() && letters.all(test)
}

fn all_bold(row: &Row) -> bool {
    all_letters(row, |c| c.bold)
}

fn all_italic(row: &Row) -> bool {
    all_letters(row, |c| c.italic)
}

/// Linhas seguidas com várias células viram tabela (a partir de 3 linhas).
const MIN_TABLE_ROWS: usize = 3;

/// A entrelinha típica do fluxo, em tamanhos de fonte (1,2 em texto comum).
fn typical_pitch(rows: &[Row]) -> f32 {
    let ratios: Vec<f32> = rows
        .windows(2)
        .filter(|w| (w[0].size - w[1].size).abs() < 0.5)
        .map(|w| (w[1].baseline - w[0].baseline) / w[1].size.max(1.0))
        .filter(|r| *r > 0.8 && *r < 3.0)
        .collect();
    if ratios.len() < 3 {
        1.2
    } else {
        median(ratios)
    }
}

fn blocks_of(rows: &[Row], body: f32) -> Vec<Block> {
    let pitch = typical_pitch(rows);
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        // Tabela: linhas consecutivas com duas células ou mais.
        let run = rows[i..].iter().take_while(|r| r.cells.len() >= 2).count();
        if run >= MIN_TABLE_ROWS {
            blocks.push(Block::Table(table(&rows[i..i + run])));
            i += run;
            continue;
        }
        let mut para: Vec<&Row> = vec![&rows[i]];
        let mut j = i + 1;
        while j < rows.len() {
            let (a, b) = (para[para.len() - 1], &rows[j]);
            if rows[j..].iter().take_while(|r| r.cells.len() >= 2).count() >= MIN_TABLE_ROWS
                || breaks_paragraph(a, b, body, pitch)
            {
                break;
            }
            para.push(b);
            j += 1;
        }
        blocks.push(paragraph(&para));
        i = j;
    }
    blocks
}

fn breaks_paragraph(a: &Row, b: &Row, body: f32, typical: f32) -> bool {
    let a_text = row_text(a);
    let b_text = row_text(b);
    if b.flow_start {
        return true;
    }
    let size = a.size.max(b.size);
    let pitch = b.baseline - a.baseline;
    // Espaço a mais entre as linhas separa parágrafos.
    if !(0.0..=size * (typical * 1.3).max(1.45)).contains(&pitch) {
        return true;
    }
    if (a.size - b.size).abs() > 0.12 * size {
        return true;
    }
    if starts_with_bullet(&b_text) {
        return true;
    }
    // Título numerado no tamanho do corpo, numa linha curta ("II. OVERVIEW OF RAG").
    let short = |r: &Row| r.x1 < r.right - 2.0 * r.size;
    if (short(a) && numbered_heading(&a_text).is_some())
        || (short(b) && numbered_heading(&b_text).is_some())
    {
        return true;
    }
    // Subtítulo numa linha curta, em negrito ou itálico, sem pontuação final.
    if short(a) && !ends_sentence(&a_text) {
        if all_bold(a) && all_bold(b) {
            return true;
        }
        if all_italic(a) && !all_italic(b) {
            return true;
        }
    }
    // Palavra partida no fim da linha ou frase que continua em minúscula: mesmo parágrafo.
    let a_end = a_text.trim_end();
    if (a_end.chars().last().is_some_and(is_hyphen) || !ends_sentence(a_end))
        && starts_lowercase(&b_text)
    {
        return false;
    }
    if all_bold(a) != all_bold(b) && (a.size > body * 0.9) {
        return true;
    }
    // Recuo da primeira linha.
    let indent = b.x0 - b.left;
    let a_indent = a.x0 - a.left;
    if indent > 0.8 * size && indent < 6.0 * size && a_indent < 0.5 * size {
        return true;
    }
    // Linha anterior curta que fecha uma frase.
    a.x1 < a.right - 3.0 * size && ends_sentence(&a_text)
}

fn style_of(c: &Ch) -> Style {
    Style {
        bold: c.bold,
        italic: c.italic,
        sup: c.sup,
    }
}

fn push_char(runs: &mut Vec<Run>, ch: char, style: Style) {
    // Espaço não muda o estilo: fica no trecho em curso.
    if ch == ' ' {
        if let Some(last) = runs.last_mut() {
            if !last.text.ends_with(' ') {
                last.text.push(' ');
            }
        }
        return;
    }
    match runs.last_mut() {
        Some(last) if last.style == style => last.text.push(ch),
        _ => runs.push(Run {
            text: ch.to_string(),
            style,
        }),
    }
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{ad}' | '\u{2}' | '‐')
}

/// Junta a linha seguinte ao parágrafo, desfazendo a hifenização no fim da linha.
fn append_row(runs: &mut Vec<Run>, row: &Row) {
    let next_text = row_text(row);
    if let Some(last) = runs.last_mut() {
        let trimmed = last.text.trim_end().to_string();
        let word = trimmed
            .rsplit(' ')
            .next()
            .unwrap_or_default()
            .trim_end_matches(is_hyphen);
        let hyphenated = trimmed.chars().last().is_some_and(is_hyphen)
            && trimmed
                .chars()
                .rev()
                .nth(1)
                .is_some_and(char::is_alphabetic);
        let next_word = next_text.split_whitespace().next().unwrap_or_default();
        if hyphenated
            && starts_lowercase(&next_text)
            && !word.contains('-')
            && !next_word.contains('-')
        {
            last.text = trimmed.trim_end_matches(is_hyphen).to_string();
        } else if hyphenated {
            // Hífen de verdade (palavra composta): junta sem espaço.
            last.text = trimmed.replace(['\u{ad}', '\u{2}'], "-");
        } else if !last.text.ends_with(' ') {
            last.text.push(' ');
        }
    }
    for (k, cell) in row.cells.iter().enumerate() {
        if k > 0 {
            push_char(runs, ' ', Style::default_plain());
        }
        for c in &cell.chars {
            push_char(runs, c.ch, style_of(c));
        }
    }
}

impl Style {
    fn default_plain() -> Self {
        Self {
            bold: false,
            italic: false,
            sup: false,
        }
    }
}

fn paragraph(rows: &[&Row]) -> Block {
    let mut runs: Vec<Run> = Vec::new();
    for row in rows {
        append_row(&mut runs, row);
    }
    let first = rows.first().map(|r| row_text(r)).unwrap_or_default();
    let list_item = starts_with_bullet(&first);
    if list_item {
        if let Some(first_run) = runs.first_mut() {
            let rest: String = first_run.text.chars().skip(2).collect();
            first_run.text = rest;
        }
    }
    let size = median(rows.iter().map(|r| r.size).collect());
    Block::Para {
        runs,
        size,
        lines: rows.len(),
        list_item,
    }
}

fn table(rows: &[Row]) -> Vec<Vec<String>> {
    // As colunas vêm da linha com mais células; cada célula vai para a coluna mais próxima.
    let template = rows
        .iter()
        .max_by_key(|r| r.cells.len())
        .map(|r| {
            r.cells
                .iter()
                .map(|c| (c.x0 + c.x1) / 2.0)
                .collect::<Vec<f32>>()
        })
        .unwrap_or_default();
    rows.iter()
        .map(|row| {
            let mut cells = vec![String::new(); template.len()];
            for cell in &row.cells {
                let center = (cell.x0 + cell.x1) / 2.0;
                let col = template
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| (*a - center).abs().total_cmp(&(*b - center).abs()))
                    .map_or(0, |(k, _)| k);
                if !cells[col].is_empty() {
                    cells[col].push(' ');
                }
                cells[col].push_str(cell.text().trim());
            }
            cells
        })
        .collect()
}

/// Junta um parágrafo que continua na coluna ou página seguinte ao bloco anterior.
fn push_block(blocks: &mut Vec<Block>, block: Block) {
    if let (
        Some(Block::Para {
            runs: prev,
            size: prev_size,
            lines: prev_lines,
            list_item: false,
        }),
        Block::Para {
            runs, size, lines, ..
        },
    ) = (blocks.last_mut(), &block)
    {
        let prev_text: String = prev.iter().map(|r| r.text.as_str()).collect();
        let next_text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let continues = (*prev_size - size).abs() < 0.5
            && *prev_lines >= 2
            && !ends_sentence(&prev_text)
            && starts_lowercase(&next_text);
        if continues {
            let trimmed = prev_text.trim_end();
            let hyphenated = trimmed.chars().last().is_some_and(is_hyphen);
            if let Some(last) = prev.last_mut() {
                if hyphenated {
                    let t = last.text.trim_end().trim_end_matches(is_hyphen).to_string();
                    last.text = t;
                } else if !last.text.ends_with(' ') {
                    last.text.push(' ');
                }
            }
            prev.extend(runs.iter().cloned());
            *prev_lines += lines;
            return;
        }
    }
    blocks.push(block);
}

// ------------------------------------------------------------------ títulos

fn plain_text(runs: &[Run]) -> String {
    runs.iter()
        .map(|r| if r.style.sup { " " } else { r.text.as_str() })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_heading_shape(runs: &[Run], lines: usize) -> bool {
    let text = plain_text(runs);
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    lines <= 3
        && !text.is_empty()
        // Equações e números soltos não são títulos.
        && !text.contains(['=', '×', '+', '−', '±', '<', '>', '≤', '≥'])
        && letters >= 2
        && letters * 2 >= visible
        && text.chars().count() <= 200
        && text.chars().any(char::is_alphabetic)
        && !text.ends_with(',')
}

/// Subtítulo em itálico: uma linha curta, toda em itálico, sem ponto final.
fn italic_heading(runs: &[Run], lines: usize) -> bool {
    let text = plain_text(runs);
    let letters: Vec<&Run> = runs
        .iter()
        .filter(|r| !r.style.sup && r.text.chars().any(char::is_alphabetic))
        .collect();
    lines == 1
        && text.chars().count() <= 80
        && !ends_sentence(&text)
        && !text.contains(['=', '×', '+'])
        && !letters.is_empty()
        && letters.iter().all(|r| r.style.italic)
}

fn bold_heading(runs: &[Run], lines: usize) -> bool {
    let text = plain_text(runs);
    let letters: Vec<&Run> = runs
        .iter()
        .filter(|r| !r.style.sup && r.text.chars().any(char::is_alphabetic))
        .collect();
    lines <= 2
        && text.chars().count() <= 120
        && !text.ends_with('.')
        && !letters.is_empty()
        && letters.iter().all(|r| r.style.bold)
}

/// Tamanhos de fonte dos títulos, do maior para o menor (no máximo 3 níveis por tamanho).
fn heading_levels(blocks: &[Block], body: f32) -> Vec<f32> {
    let mut sizes: Vec<f32> = blocks
        .iter()
        .filter_map(|b| match b {
            Block::Para {
                runs, size, lines, ..
            } if *size >= body * 1.15 && is_heading_shape(runs, *lines) => Some(*size),
            _ => None,
        })
        .collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    let mut levels: Vec<f32> = Vec::new();
    for s in sizes {
        if levels.last().is_none_or(|l| l - s > 0.6) {
            levels.push(s);
        }
    }
    levels
}

fn heading_level(
    runs: &[Run],
    size: f32,
    lines: usize,
    body: f32,
    levels: &[f32],
) -> Option<usize> {
    if size >= body * 1.15 && is_heading_shape(runs, lines) {
        let rank = levels
            .iter()
            .position(|l| (l - size).abs() <= 0.6)
            .unwrap_or(levels.len());
        return Some((rank + 1).min(3));
    }
    if size < body * 0.9 {
        return None;
    }
    if bold_heading(runs, lines) || italic_heading(runs, lines) {
        return Some(4);
    }
    (lines == 1)
        .then(|| numbered_heading(&plain_text(runs)))
        .flatten()
}

/// Título no tamanho do corpo reconhecido pela numeração ("I. INTRODUCTION", "A. Naive RAG",
/// "2.1 Data") ou por estar todo em maiúsculas ("METHODS").
fn numbered_heading(text: &str) -> Option<usize> {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    if text.chars().count() > 80
        || text.ends_with('.')
        || text.contains([',', '=', '×', '+', '−', '±'])
        || letters < 3
        || letters * 2 < visible
    {
        return None;
    }
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    let rest_starts_upper = rest
        .trim_start()
        .chars()
        .next()
        .is_some_and(char::is_uppercase);
    let roman = first
        .strip_suffix('.')
        .is_some_and(|r| !r.is_empty() && r.chars().all(|c| matches!(c, 'I' | 'V' | 'X')));
    let letter = first.len() == 2
        && first.ends_with('.')
        && first.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && rest.split_whitespace().count() >= 2;
    let numbers: Vec<&str> = first.trim_end_matches('.').split('.').collect();
    let numeric = numbers
        .iter()
        .all(|n| (1..=2).contains(&n.len()) && n.chars().all(|c| c.is_ascii_digit()));
    if rest_starts_upper && roman {
        Some(2)
    } else if rest_starts_upper && letter {
        Some(3)
    } else if rest_starts_upper && numeric {
        Some((numbers.len() + 1).min(4))
    } else if letters >= 4
        && text
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase)
    {
        Some(2)
    } else {
        None
    }
}

// ------------------------------------------------------------------ saída

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|")
}

fn render(block: &Block, body: f32, levels: &[f32]) -> String {
    match block {
        Block::Table(rows) => {
            let mut out = String::new();
            for (k, row) in rows.iter().enumerate() {
                let cells: Vec<String> = row.iter().map(|c| escape_cell(c)).collect();
                out.push_str(&format!("|{}|\n", cells.join("|")));
                if k == 0 {
                    out.push_str(&format!("|{}|\n", vec!["---"; row.len()].join("|")));
                }
            }
            out
        }
        Block::Para {
            runs,
            size,
            lines,
            list_item,
        } => {
            if let Some(level) = heading_level(runs, *size, *lines, body, levels) {
                return format!("{} {}", "#".repeat(level), plain_text(runs));
            }
            let text = styled(runs);
            if *list_item {
                format!("- {text}")
            } else {
                text
            }
        }
    }
}

/// O texto com negrito, itálico e sobrescrito em Markdown.
fn styled(runs: &[Run]) -> String {
    let mut out = String::new();
    for run in runs {
        let lead = run.text.len() - run.text.trim_start().len();
        let core = run.text.trim();
        let trail = !core.is_empty() && run.text.ends_with(' ');
        if lead > 0 && !out.ends_with(' ') && !out.is_empty() {
            out.push(' ');
        }
        if core.is_empty() {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        let has_word = core.chars().any(char::is_alphanumeric);
        if run.style.sup {
            out.push_str(&format!("<sup>{core}</sup>"));
        } else if has_word && (run.style.bold || run.style.italic) {
            let (open, close) = match (run.style.bold, run.style.italic) {
                (true, true) => ("**_", "_**"),
                (true, false) => ("**", "**"),
                _ => ("_", "_"),
            };
            out.push_str(open);
            out.push_str(core);
            out.push_str(close);
        } else {
            out.push_str(core);
        }
        if trail {
            out.push(' ');
        }
    }
    out.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        // Fim de negrito colado no começo de outro: um negrito só.
        .replace("****", "")
        // A marca de nota fica colada na palavra.
        .replace(" <sup>", "<sup>")
}

#[cfg(test)]
mod tests;
