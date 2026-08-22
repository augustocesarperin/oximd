use oximd_core::{BlockKind, DocumentAstNode, StructuredBlockOut, StructuredDocumentOut};

pub fn build_document_ast(document: &StructuredDocumentOut) -> DocumentAstNode {
    let mut root = node("root".to_string(), "document");
    root.level = Some(0);
    let mut open_sections: Vec<(usize, DocumentAstNode)> = Vec::new();

    for block in document.pages.iter().flat_map(|page| &page.blocks) {
        if block.kind == BlockKind::Heading {
            let level = block.heading_level.unwrap_or(1);
            while open_sections
                .last()
                .is_some_and(|(open_level, _)| *open_level >= level)
            {
                close_section(&mut open_sections, &mut root);
            }
            let mut section = node(format!("{}-section", block.id), "section");
            section.title = Some(block.text.clone());
            section.level = Some(level);
            open_sections.push((level, section));
        }
        let parent = open_sections
            .last_mut()
            .map_or(&mut root, |(_, section)| section);
        parent.children.push(block_node(block));
    }

    while !open_sections.is_empty() {
        close_section(&mut open_sections, &mut root);
    }
    root
}

fn close_section(open_sections: &mut Vec<(usize, DocumentAstNode)>, root: &mut DocumentAstNode) {
    if let Some((_, section)) = open_sections.pop() {
        let parent = open_sections.last_mut().map_or(root, |(_, parent)| parent);
        parent.children.push(section);
    }
}

fn node(id: String, node_type: &str) -> DocumentAstNode {
    DocumentAstNode {
        id,
        node_type: node_type.to_string(),
        title: None,
        level: None,
        text: None,
        bbox: None,
        table: None,
        block_ref: None,
        children: Vec::new(),
    }
}

fn block_node(block: &StructuredBlockOut) -> DocumentAstNode {
    let is_heading = block.kind == BlockKind::Heading;
    let mut leaf = node(block.id.clone(), block.kind.as_str());
    leaf.level = block.heading_level.filter(|_| is_heading);
    leaf.text = Some(block.text.clone());
    leaf.bbox = block.bbox.clone();
    leaf.table = block.table.clone().filter(|_| !is_heading);
    leaf.block_ref = Some(block.id.clone());
    leaf
}
