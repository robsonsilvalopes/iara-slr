//! Arquivos que entram e saem do AI LitReview: planilhas (Excel, ODS, CSV), textos de
//! exportações bibliográficas e planilhas XLSX geradas pelo app.

use std::path::Path;

use calamine::{open_workbook_auto, Data, Reader};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("a planilha não pôde ser lida: {0}")]
    Spreadsheet(String),
    #[error("a planilha não tem nenhuma aba")]
    EmptyWorkbook,
    #[error("formato de arquivo não suportado")]
    UnsupportedFormat,
    #[error("a planilha não pôde ser gravada: {0}")]
    Xlsx(String),
}

/// Extensões de planilha aceitas na importação de estudos.
pub const SHEET_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xls", "ods", "csv"];

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Texto em UTF-8 (sem BOM); se não for UTF-8 válido, lê como ISO-8859-1, como a web faz com
/// `mb_convert_encoding` nas exportações BibTeX/RIS.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

pub fn read_text(path: &Path) -> Result<String, IoError> {
    Ok(decode_text(&std::fs::read(path)?))
}

/// Valor de uma célula como o `toArray()` do PhpSpreadsheet a entregaria ao PHP.
fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::Bool(true) => "1".into(),
        Data::Bool(false) => String::new(),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
        other => other.to_string(),
    }
}

/// Linhas da primeira aba (ou do CSV), cada célula como texto.
pub fn read_sheet(path: &Path) -> Result<Vec<Vec<String>>, IoError> {
    match extension(path).as_str() {
        "csv" | "txt" => Ok(parse_csv(&read_text(path)?)),
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => {
            let mut workbook =
                open_workbook_auto(path).map_err(|e| IoError::Spreadsheet(e.to_string()))?;
            let range = workbook
                .worksheet_range_at(0)
                .ok_or(IoError::EmptyWorkbook)?
                .map_err(|e| IoError::Spreadsheet(e.to_string()))?;
            Ok(range
                .rows()
                .map(|row| row.iter().map(cell_text).collect())
                .collect())
        }
        _ => Err(IoError::UnsupportedFormat),
    }
}

/// Separador mais frequente na primeira linha, fora de aspas (vírgula, ponto e vírgula, tab
/// ou barra vertical), como a detecção do leitor CSV do PhpSpreadsheet.
fn guess_delimiter(text: &str) -> u8 {
    let first = text.lines().next().unwrap_or("");
    let mut counts = [(b',', 0usize), (b';', 0), (b'\t', 0), (b'|', 0)];
    let mut quoted = false;
    for b in first.bytes() {
        if b == b'"' {
            quoted = !quoted;
        } else if !quoted {
            if let Some(c) = counts.iter_mut().find(|(d, _)| *d == b) {
                c.1 += 1;
            }
        }
    }
    counts
        .iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map_or(b',', |(d, _)| *d)
}

pub fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(guess_delimiter(text))
        .from_reader(text.as_bytes());
    reader
        .records()
        .filter_map(Result::ok)
        .map(|r| r.iter().map(str::to_string).collect())
        .collect()
}

/// Uma planilha simples: cabeçalho em destaque e colunas de texto longo com largura fixa e
/// quebra de linha.
pub struct Table<'a> {
    pub sheet: &'a str,
    pub headers: &'a [&'a str],
    pub rows: Vec<Vec<String>>,
    /// (coluna, largura) das colunas de texto longo.
    pub wrapped: &'a [(u16, f64)],
    /// Colunas de números: um valor que se lê como número vira célula numérica.
    pub numeric: &'a [u16],
}

pub fn write_xlsx(path: &Path, table: &Table) -> Result<(), IoError> {
    write_xlsx_sheets(path, std::slice::from_ref(table))
}

/// Várias abas num arquivo. Uma aba sem cabeçalho é uma lista de "campo, valor", com a primeira
/// coluna em negrito (como a aba "Screening" da web).
pub fn write_xlsx_sheets(path: &Path, tables: &[Table]) -> Result<(), IoError> {
    let err = |e: rust_xlsxwriter::XlsxError| IoError::Xlsx(e.to_string());
    let mut workbook = Workbook::new();
    let header = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x4472C4))
        .set_align(FormatAlign::Center);
    let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);
    let bold = Format::new().set_bold();

    for table in tables {
        let sheet = workbook.add_worksheet();
        sheet.set_name(table.sheet).map_err(err)?;
        for (c, h) in table.headers.iter().enumerate() {
            let c = u16::try_from(c).map_err(|_| IoError::Xlsx("colunas demais".into()))?;
            sheet
                .write_string_with_format(0, c, *h, &header)
                .map_err(err)?;
        }
        let first_row = usize::from(!table.headers.is_empty());
        for (r, row) in table.rows.iter().enumerate() {
            let r =
                u32::try_from(r + first_row).map_err(|_| IoError::Xlsx("linhas demais".into()))?;
            for (c, value) in row.iter().enumerate() {
                let c = u16::try_from(c).map_err(|_| IoError::Xlsx("colunas demais".into()))?;
                if table.wrapped.iter().any(|(w, _)| *w == c) {
                    sheet
                        .write_string_with_format(r, c, value, &wrap)
                        .map_err(err)?;
                } else if let Some(n) = table
                    .numeric
                    .contains(&c)
                    .then(|| value.parse::<f64>().ok())
                    .flatten()
                {
                    sheet.write_number(r, c, n).map_err(err)?;
                } else if table.headers.is_empty() && c == 0 {
                    sheet
                        .write_string_with_format(r, c, value, &bold)
                        .map_err(err)?;
                } else {
                    sheet.write_string(r, c, value).map_err(err)?;
                }
            }
        }
        sheet.autofit();
        for (c, width) in table.wrapped {
            sheet.set_column_width(*c, *width).map_err(err)?;
        }
    }
    workbook.save(path).map_err(err)
}

/// Uma linha do checklist PRISMA na planilha.
pub struct ChecklistLine<'a> {
    pub section: &'a str,
    pub topic: &'a str,
    pub id: &'a str,
    pub text: &'a str,
    pub status: &'a str,
    pub location: &'a str,
    pub notes: &'a str,
    pub suggestion: &'a str,
}

/// O checklist PRISMA 2020 como na web (`checklistXlsx`): título, cabeçalho, uma faixa por
/// seção, colunas com quebra de linha e a citação no fim.
pub fn write_checklist_xlsx(
    path: &Path,
    title: &str,
    lines: &[ChecklistLine],
    citation: &str,
) -> Result<(), IoError> {
    let err = |e: rust_xlsxwriter::XlsxError| IoError::Xlsx(e.to_string());
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("PRISMA 2020 checklist").map_err(err)?;
    let title_format = Format::new().set_bold().set_font_size(13);
    let header = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x4472C4));
    let section = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xD9E1F2));
    let wrap = Format::new().set_text_wrap().set_align(FormatAlign::Top);

    sheet
        .write_string_with_format(0, 0, title, &title_format)
        .map_err(err)?;
    let headers = [
        "Section and Topic",
        "Item #",
        "Checklist item",
        "Status",
        "Location where item is reported",
        "Notes",
        "Recorded in the tool",
    ];
    for (c, h) in (0u16..).zip(headers) {
        sheet
            .write_string_with_format(2, c, h, &header)
            .map_err(err)?;
    }
    let mut r: u32 = 3;
    let mut current = None;
    for line in lines {
        if current != Some(line.section) {
            current = Some(line.section);
            sheet
                .merge_range(r, 0, r, 6, line.section, &section)
                .map_err(err)?;
            r += 1;
        }
        for (c, v) in (0u16..).zip([
            line.topic,
            line.id,
            line.text,
            line.status,
            line.location,
            line.notes,
            line.suggestion,
        ]) {
            sheet
                .write_string_with_format(r, c, v, &wrap)
                .map_err(err)?;
        }
        r += 1;
    }
    for (c, width) in (0u16..).zip([24.0, 8.0, 70.0, 16.0, 30.0, 40.0, 60.0]) {
        sheet.set_column_width(c, width).map_err(err)?;
    }
    r += 1;
    sheet
        .merge_range(r, 0, r, 6, citation, &Format::new())
        .map_err(err)?;
    workbook.save(path).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_latin1_when_not_utf8() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFol\xC3\xA1"), "olá");
        assert_eq!(decode_text(b"ol\xE1"), "olá");
    }

    #[test]
    fn csv_with_semicolons_and_quotes() {
        let rows = parse_csv("Title;Year\n\"A; B\";2020\nC;\n");
        assert_eq!(
            rows,
            vec![
                vec!["Title".to_string(), "Year".into()],
                vec!["A; B".into(), "2020".into()],
                vec!["C".into(), String::new()],
            ]
        );
        assert_eq!(parse_csv("a,b\n1,2")[1], vec!["1", "2"]);
    }

    #[test]
    fn xlsx_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("t.xlsx");
        write_xlsx(
            &path,
            &Table {
                sheet: "Included Studies",
                headers: &["ID", "Title", "Year"],
                rows: vec![vec!["S1".into(), "Título".into(), "2020".into()]],
                wrapped: &[(1, 60.0)],
                numeric: &[],
            },
        )
        .expect("grava");
        let rows = read_sheet(&path).expect("lê");
        assert_eq!(rows[0], vec!["ID", "Title", "Year"]);
        assert_eq!(rows[1], vec!["S1", "Título", "2020"]);
    }

    #[test]
    fn several_sheets_and_key_value_sheet() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("s.xlsx");
        write_xlsx_sheets(
            &path,
            &[
                Table {
                    sheet: "Studies",
                    headers: &["Custom ID"],
                    rows: vec![vec!["S1".into()]],
                    wrapped: &[],
                    numeric: &[],
                },
                Table {
                    sheet: "Screening",
                    headers: &[],
                    rows: vec![vec!["Name".into(), "Ana".into()]],
                    wrapped: &[],
                    numeric: &[],
                },
            ],
        )
        .expect("grava");
        // A primeira aba é a que se lê.
        assert_eq!(read_sheet(&path).expect("lê")[1], vec!["S1"]);
    }

    #[test]
    fn whole_floats_lose_the_decimal() {
        assert_eq!(cell_text(&Data::Float(2020.0)), "2020");
        assert_eq!(cell_text(&Data::Float(1.5)), "1.5");
        assert_eq!(cell_text(&Data::Bool(true)), "1");
    }
}
