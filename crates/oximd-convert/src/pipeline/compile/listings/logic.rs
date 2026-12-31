use oximd_core::{BlockRole, StructuredPageRecord, number_blocks};
use oximd_markdown::is_logic_clause as clause;

pub(crate) fn separate_clauses(page: &mut StructuredPageRecord) {
    if !page
        .iter()
        .any(|b| b.text.contains(':') && b.raw_lines.iter().any(|s| clause(s)))
    {
        return;
    }
    let original = std::mem::take(page);
    page.reserve(original.len());
    for mut block in original {
        if block.table_grid.is_some()
            || !matches!(block.role, None | Some(BlockRole::Paragraph))
            || block.lines.len() != block.raw_lines.len()
            || !block.text.contains(':')
        {
            page.push(block);
            continue;
        }
        let Some(start) = block.raw_lines.iter().position(|s| clause(s)) else {
            page.push(block);
            continue;
        };
        let count = block.raw_lines[start..]
            .iter()
            .take_while(|s| clause(s))
            .count();
        if start > 0 {
            let clauses = block.split_off_lines(start);
            page.push(block);
            block = clauses;
        }
        let tail = (count < block.raw_lines.len()).then(|| block.split_off_lines(count));
        block.role = Some(BlockRole::Code);
        for (raw, line) in block.raw_lines.iter_mut().zip(&mut block.lines) {
            if raw.contains(":−") {
                *raw = raw.replace(":−", ":-");
                line.text = line.text.replace(":−", ":-");
                for span in &mut line.spans {
                    if span.text.contains('−') {
                        span.text = span.text.replace('−', "-");
                    }
                }
            }
        }
        block.text = block.raw_lines.join("\n");
        page.push(block);
        page.extend(tail);
    }
    number_blocks(page);
}

#[cfg(test)]
mod tests {
    use super::*;

    use oximd_core::{BlockKind, StructuredBlockRecord, StructuredLineRecord};

    #[test]
    fn rules_and_probabilities_are_not_display_math() {
        let lines = [
            "A sample:",
            "walk(A,B) :− step(A,B).",
            "0.4 :: step(1, 2). 0.1 :: step(2, 3).",
            "The query follows.",
        ];
        let mut page = vec![StructuredBlockRecord {
            raw_lines: lines.iter().map(|s| s.to_string()).collect(),
            text: lines.join("\n"),
            lines: lines
                .iter()
                .map(|s| StructuredLineRecord {
                    text: s.to_string(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }];
        separate_clauses(&mut page);
        assert_eq!(page.len(), 3);
        let rendered = oximd_markdown::render_structured_payload_markdown(
            BlockKind::Code,
            None,
            0,
            &page[1].lines,
            None,
            false,
        );
        assert!(rendered[0].starts_with("```"));
        assert_eq!(page[1].role, Some(BlockRole::Code));
        assert_eq!(
            page[1].text,
            "walk(A,B) :- step(A,B).\n0.4 :: step(1, 2). 0.1 :: step(2, 3)."
        );
        assert!(page.iter().all(StructuredBlockRecord::lines_in_step));
        for s in [
            "p(X) := f(X).",
            "A :− 1.",
            "τ :: α.",
            "std::pair.",
            "A rule: p(X) :- q(X).",
            "0.3 :: f(X) + g(X).",
        ] {
            assert!(!clause(s), "{s}");
        }
    }
}
