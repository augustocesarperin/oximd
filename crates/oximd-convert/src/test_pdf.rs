const PAGE_HEIGHT: f64 = 792.0;

#[derive(Clone, Copy)]
pub(crate) enum Font {
    Helvetica,
    HelveticaBold,
    Courier,
}

impl Font {
    fn resource(self) -> &'static str {
        match self {
            Self::Helvetica => "F1",
            Self::HelveticaBold => "F2",
            Self::Courier => "F3",
        }
    }
}

pub(crate) struct TextRun {
    font: Font,
    size: f64,
    x: f64,
    baseline: f64,
    text: String,
}

pub(crate) fn text(
    font: Font,
    size: f64,
    x: f64,
    baseline: f64,
    text: impl Into<String>,
) -> TextRun {
    TextRun {
        font,
        size,
        x,
        baseline,
        text: text.into(),
    }
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
        .replace('\u{2013}', "\\226")
        .replace('\u{2022}', "\\225")
}

pub(crate) fn pdf_of_pages(pages: &[Vec<TextRun>]) -> Vec<u8> {
    const FIRST_PAGE_OBJECT: usize = 6;
    let page_ids: Vec<usize> = (0..pages.len())
        .map(|page| FIRST_PAGE_OBJECT + 2 * page)
        .collect();
    let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
    ];
    for base_font in ["Helvetica", "Helvetica-Bold", "Courier"] {
        objects.push(format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>"
        ));
    }
    for (runs, id) in pages.iter().zip(&page_ids) {
        let content: String = runs
            .iter()
            .map(|run| {
                format!(
                    "BT /{} {} Tf {} {} Td ({}) Tj ET\n",
                    run.font.resource(),
                    run.size,
                    run.x,
                    PAGE_HEIGHT - run.baseline,
                    escaped(&run.text)
                )
            })
            .collect();
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 {PAGE_HEIGHT}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {} 0 R >>",
            id + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    pdf_of_objects(&objects)
}

pub(crate) fn pdf_of_objects(objects: &[String]) -> Vec<u8> {
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    pdf.into_bytes()
}
