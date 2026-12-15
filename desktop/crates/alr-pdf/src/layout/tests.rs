use super::*;

const W: f32 = 600.0;
const H: f32 = 800.0;

#[derive(Clone, Copy)]
struct Font {
    size: f32,
    bold: bool,
    italic: bool,
}

const BODY: Font = Font {
    size: 10.0,
    bold: false,
    italic: false,
};
const BOLD: Font = Font {
    size: 10.0,
    bold: true,
    italic: false,
};
const ITALIC: Font = Font {
    size: 10.0,
    bold: false,
    italic: true,
};
const TITLE: Font = Font {
    size: 16.0,
    bold: true,
    italic: false,
};
const SECTION: Font = Font {
    size: 12.0,
    bold: true,
    italic: false,
};
const SMALL: Font = Font {
    size: 7.0,
    bold: false,
    italic: false,
};

/// Writes `text` from `x` on the baseline `y`; returns where the writing stopped.
fn write(out: &mut Vec<Glyph>, text: &str, x: f32, y: f32, f: Font) -> f32 {
    let w = f.size * 0.5;
    let mut x = x;
    for ch in text.chars() {
        if ch == ' ' {
            out.push(Glyph::space());
            x += w * 0.6;
            continue;
        }
        out.push(Glyph {
            ch,
            x0: x,
            x1: x + w,
            top: y - f.size * 0.8,
            bottom: y + f.size * 0.2,
            baseline: y,
            size: f.size,
            bold: f.bold,
            italic: f.italic,
        });
        x += w;
    }
    x
}

fn line(out: &mut Vec<Glyph>, text: &str, x: f32, y: f32, f: Font) {
    write(out, text, x, y, f);
}

fn page(glyphs: Vec<Glyph>) -> PageGlyphs {
    PageGlyphs {
        width: W,
        height: H,
        glyphs,
    }
}

/// Filler text to go over the minimum of letters per page.
const FILLER: &str = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor";

fn filler(out: &mut Vec<Glyph>, x: f32, mut y: f32, lines: usize) -> f32 {
    for _ in 0..lines {
        line(out, FILLER, x, y, BODY);
        y += 12.0;
    }
    y
}

fn md(pages: Vec<PageGlyphs>) -> String {
    markdown(&pages).expect("text")
}

#[test]
fn joins_lines_and_undoes_hyphenation() {
    let mut g = Vec::new();
    line(
        &mut g,
        "Systematic reviews are slow and expen-",
        50.0,
        100.0,
        BODY,
    );
    line(
        &mut g,
        "sive, so we evaluate state-of-the-",
        50.0,
        112.0,
        BODY,
    );
    line(&mut g, "Art models here.", 50.0, 124.0, BODY);
    filler(&mut g, 50.0, 200.0, 3);
    let out = md(vec![page(g)]);
    assert!(
        out.starts_with(
            "Systematic reviews are slow and expensive, so we evaluate state-of-the-Art models here.\n\n"
        ),
        "{out}"
    );
}

#[test]
fn headings_by_size_and_bold() {
    let mut g = Vec::new();
    line(&mut g, "A Study of Screening", 50.0, 60.0, TITLE);
    line(&mut g, "1 Introduction", 50.0, 100.0, SECTION);
    line(&mut g, "Methods overview", 50.0, 130.0, BOLD);
    let y = filler(&mut g, 50.0, 145.0, 3);
    line(
        &mut g,
        "Not a heading because it ends.",
        50.0,
        y + 20.0,
        BOLD,
    );
    filler(&mut g, 50.0, y + 40.0, 2);
    let out = md(vec![page(g)]);
    assert!(
        out.starts_with(
            "# A Study of Screening\n\n## 1 Introduction\n\n#### Methods overview\n\nLorem"
        ),
        "{out}"
    );
    assert!(
        out.contains("\n\n**Not a heading because it ends.**\n\n"),
        "{out}"
    );
}

#[test]
fn bold_and_italic_runs() {
    let mut g = Vec::new();
    let x = write(&mut g, "Abstract ", 50.0, 100.0, BOLD);
    write(&mut g, "Reviews take months.", x, 100.0, ITALIC);
    filler(&mut g, 50.0, 140.0, 3);
    let out = md(vec![page(g)]);
    assert!(
        out.starts_with("**Abstract** _Reviews take months._\n\n"),
        "{out}"
    );
}

#[test]
fn two_columns_are_read_left_then_right() {
    let mut g = Vec::new();
    line(
        &mut g,
        "Full width title of the paper here",
        50.0,
        60.0,
        TITLE,
    );
    // The two columns on the same line grid, written interleaved in the PDF.
    for k in 0..8 {
        let y = 120.0 + 12.0 * k as f32;
        line(
            &mut g,
            &format!("left column line number {k} goes on and on"),
            50.0,
            y,
            BODY,
        );
        line(
            &mut g,
            &format!("right column line number {k} goes on and on"),
            320.0,
            y,
            BODY,
        );
    }
    let out = md(vec![page(g)]);
    let left = out.find("left column line number 7").expect("esquerda");
    let right = out.find("right column line number 0").expect("direita");
    assert!(out.starts_with("# Full width title"), "{out}");
    assert!(left < right, "{out}");
    // The left column does not end a sentence: does it continue in the right one? No: it starts in
    // lowercase, so it becomes a single paragraph.
    assert_eq!(out.matches("\n\n").count(), 1, "{out}");
}

#[test]
fn repeated_headers_and_page_numbers_are_removed() {
    let mut pages = Vec::new();
    for n in 1..=4 {
        let mut g = Vec::new();
        line(
            &mut g,
            &format!("Journal of Reviews {n} (2024)"),
            50.0,
            30.0,
            SMALL,
        );
        filler(&mut g, 50.0, 100.0, 4);
        line(&mut g, &format!("{n}"), 300.0, 780.0, SMALL);
        line(&mut g, "Page 3 of 9", 500.0, 780.0, SMALL);
        pages.push(page(g));
    }
    let out = md(pages);
    assert!(!out.contains("Journal"), "{out}");
    assert!(!out.contains("Page"), "{out}");
    assert!(
        !out.lines()
            .any(|l| l.trim().chars().all(|c| c.is_ascii_digit()) && !l.trim().is_empty()),
        "{out}"
    );
}

#[test]
fn simple_table() {
    let mut g = Vec::new();
    filler(&mut g, 50.0, 60.0, 3);
    for (k, (a, b, c)) in [
        ("Model", "Recall", "Precision"),
        ("GPT-4", "0.95", "0.40"),
        ("Llama 3", "0.91", "0.35"),
    ]
    .iter()
    .enumerate()
    {
        let y = 150.0 + 12.0 * k as f32;
        line(&mut g, a, 50.0, y, BODY);
        line(&mut g, b, 200.0, y, BODY);
        line(&mut g, c, 350.0, y, BODY);
    }
    let out = md(vec![page(g)]);
    assert!(
        out.contains(
            "|Model|Recall|Precision|\n|---|---|---|\n|GPT-4|0.95|0.40|\n|Llama 3|0.91|0.35|"
        ),
        "{out}"
    );
}

#[test]
fn superscript_marks() {
    let mut g = Vec::new();
    let x = write(&mut g, "Ana Silva", 50.0, 100.0, BODY);
    write(&mut g, "1", x, 96.0, SMALL);
    filler(&mut g, 50.0, 140.0, 3);
    let out = md(vec![page(g)]);
    assert!(out.starts_with("Ana Silva<sup>1</sup>\n\n"), "{out}");
}

#[test]
fn ligatures_and_bullets() {
    let mut g = Vec::new();
    line(&mut g, "The ﬁrst ﬂow.", 50.0, 100.0, BODY);
    line(&mut g, "• one item", 50.0, 112.0, BODY);
    line(&mut g, "• another item", 50.0, 124.0, BODY);
    filler(&mut g, 50.0, 160.0, 3);
    let out = md(vec![page(g)]);
    assert!(
        out.starts_with("The first flow.\n\n- one item\n\n- another item\n\n"),
        "{out}"
    );
}

#[test]
fn paragraph_continues_on_next_page() {
    let mut p1 = Vec::new();
    let y = filler(&mut p1, 50.0, 100.0, 3);
    line(&mut p1, "the sentence continues on the", 50.0, y, BODY);
    let mut p2 = Vec::new();
    line(&mut p2, "next page without a break.", 50.0, 100.0, BODY);
    filler(&mut p2, 50.0, 140.0, 3);
    let out = md(vec![page(p1), page(p2)]);
    assert!(
        out.contains("continues on the next page without a break."),
        "{out}"
    );
}

#[test]
fn scanned_pdf_has_no_text() {
    let mut g = Vec::new();
    line(&mut g, "Downloaded from somewhere", 50.0, 100.0, SMALL);
    assert_eq!(markdown(&[page(g)]), Err(NoText));
    assert_eq!(markdown(&[]), Err(NoText));
}

#[test]
fn numbered_and_capital_headings() {
    assert_eq!(numbered_heading("I. INTRODUCTION"), Some(2));
    assert_eq!(numbered_heading("A. Naive RAG"), Some(3));
    assert_eq!(numbered_heading("2.1 Data collection"), Some(3));
    assert_eq!(numbered_heading("3 Results"), Some(2));
    assert_eq!(numbered_heading("METHODS"), Some(2));
    assert_eq!(numbered_heading("A. Silva, B. Lima"), None);
    assert_eq!(numbered_heading("1. We propose a new method."), None);
    assert_eq!(numbered_heading("2024 was a year"), None);
    assert_eq!(numbered_heading("Results show gains"), None);
}

#[test]
fn drop_cap_joins_the_paragraph() {
    let mut g = Vec::new();
    line(
        &mut g,
        "L",
        50.0,
        110.0,
        Font {
            size: 30.0,
            bold: false,
            italic: false,
        },
    );
    line(
        &mut g,
        "arge language models are useful in many tasks and settings,",
        80.0,
        100.0,
        BODY,
    );
    line(
        &mut g,
        "including systematic reviews of the literature.",
        80.0,
        112.0,
        BODY,
    );
    filler(&mut g, 50.0, 160.0, 3);
    let out = md(vec![page(g)]);
    assert!(out.starts_with("Large language models are useful"), "{out}");
}
