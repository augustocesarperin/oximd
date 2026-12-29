use std::collections::HashMap;

use oximd_markdown::Block;

use super::drawing::words_of;
use super::xml::{Element, Tree};

const MAX_DEPTH: usize = 32;

pub(super) fn blocks(tree: &Tree) -> Vec<Block> {
    let root = tree.root();
    let mut texts = HashMap::new();
    let mut top = None;
    for point in root
        .child("dgm:ptLst")
        .into_iter()
        .flat_map(Element::children)
    {
        let Some(id) = point.attr("modelId") else {
            continue;
        };
        match point.attr("type").unwrap_or("node") {
            "doc" => top = Some(id),
            "node" | "asst" => {
                texts.insert(id, point.child("dgm:t").map_or_else(String::new, words_of));
            }
            _ => {}
        }
    }
    let mut parts: HashMap<&str, Vec<(u32, &str)>> = HashMap::new();
    for line in root
        .child("dgm:cxnLst")
        .into_iter()
        .flat_map(Element::children)
    {
        if let (Some(from), Some(to)) = (line.attr("srcId"), line.attr("destId"))
            && line.attr("type").is_none_or(|kind| kind == "parOf")
            && texts.contains_key(to)
        {
            let order = line.attr("srcOrd").and_then(|order| order.parse().ok());
            parts
                .entry(from)
                .or_default()
                .push((order.unwrap_or(0), to));
        }
    }
    parts
        .values_mut()
        .for_each(|parts| parts.sort_by_key(|&(order, _)| order));
    top.and_then(|top| list(top, &texts, &mut parts, 0))
        .into_iter()
        .collect()
}

fn list<'t>(
    of: &str,
    texts: &HashMap<&str, String>,
    parts: &mut HashMap<&'t str, Vec<(u32, &'t str)>>,
    depth: usize,
) -> Option<Block> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut items = Vec::new();
    for (_, part) in parts.remove(of)? {
        let text = texts.get(part).filter(|text| !text.is_empty());
        let mut item: Vec<Block> = text.cloned().map(Block::Paragraph).into_iter().collect();
        item.extend(list(part, texts, parts, depth + 1));
        if !item.is_empty() {
            items.push(item);
        }
    }
    (!items.is_empty()).then_some(Block::List {
        ordered: false,
        start: 1,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_markdown::render_blocks;

    #[test]
    fn a_diagram_is_a_list_in_the_order_of_its_lines() {
        let point = |id: &str, text: &str| {
            format!(
                "<dgm:pt modelId='{id}'><dgm:t><a:p><a:r><a:t>{text}</a:t></a:r></a:p></dgm:t></dgm:pt>"
            )
        };
        let line = |from: &str, to: &str, order: u32| {
            format!("<dgm:cxn modelId='{from}{to}' srcId='{from}' destId='{to}' srcOrd='{order}'/>")
        };
        let source = format!(
            "<dgm:dataModel xmlns:dgm='http://schemas.openxmlformats.org/drawingml/2006/diagram'
                xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main'>
             <dgm:ptLst><dgm:pt modelId='0' type='doc'/>{}{}{}{}
               <dgm:pt modelId='9' type='parTrans'/></dgm:ptLst>
             <dgm:cxnLst>{}{}{}{}
               <dgm:cxn modelId='x' type='presOf' srcId='1' destId='2'/></dgm:cxnLst></dgm:dataModel>",
            point("1", "Plan"),
            point("2", "Build"),
            point("3", "Draw"),
            point("4", ""),
            line("0", "2", 1),
            line("0", "1", 0),
            line("1", "3", 0),
            line("2", "1", 0),
        );
        let tree = Tree::parse(source.as_bytes()).unwrap();
        assert_eq!(
            render_blocks(&blocks(&tree)),
            "- Plan\n  - Draw\n- Build\n  - Plan"
        );
    }
}
