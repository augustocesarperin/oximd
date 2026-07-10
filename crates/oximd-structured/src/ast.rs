use oximd_core::{DocumentAstNode, StructuredDocumentOut};

pub fn build_document_ast(document: &StructuredDocumentOut) -> Option<DocumentAstNode> {
    struct AstBuilderNode {
        node: DocumentAstNode,
        level: usize,
    }

    let root = DocumentAstNode {
        id: "root".to_string(),
        node_type: "document".to_string(),
        title: None,
        level: Some(0),
        text: None,
        bbox: None,
        table: None,
        block_ref: None,
        children: vec![],
    };

    let mut stack: Vec<AstBuilderNode> = vec![AstBuilderNode {
        node: root,
        level: 0,
    }];

    for page in &document.pages {
        for block in &page.blocks {
            if block.kind == "heading" {
                let level = block.heading_level.unwrap_or(1);

                while stack.len() > 1 {
                    if stack.last().unwrap().level >= level {
                        let popped = stack.pop().unwrap();
                        stack.last_mut().unwrap().node.children.push(popped.node);
                    } else {
                        break;
                    }
                }

                let section_node = DocumentAstNode {
                    id: format!("{}-section", block.id),
                    node_type: "section".to_string(),
                    title: Some(block.text.clone()),
                    level: Some(level),
                    text: None,
                    bbox: None,
                    table: None,
                    block_ref: None,
                    children: vec![],
                };
                stack.push(AstBuilderNode {
                    node: section_node,
                    level,
                });

                let heading_block = DocumentAstNode {
                    id: block.id.clone(),
                    node_type: block.kind.clone(),
                    title: None,
                    level: block.heading_level,
                    text: Some(block.text.clone()),
                    bbox: block.bbox.clone(),
                    table: None,
                    block_ref: Some(block.id.clone()),
                    children: vec![],
                };
                stack.last_mut().unwrap().node.children.push(heading_block);
            } else {
                let leaf = DocumentAstNode {
                    id: block.id.clone(),
                    node_type: block.kind.clone(),
                    title: None,
                    level: None,
                    text: Some(block.text.clone()),
                    bbox: block.bbox.clone(),
                    table: block.table.clone(),
                    block_ref: Some(block.id.clone()),
                    children: vec![],
                };
                stack.last_mut().unwrap().node.children.push(leaf);
            }
        }
    }

    while stack.len() > 1 {
        let popped = stack.pop().unwrap();
        stack.last_mut().unwrap().node.children.push(popped.node);
    }

    Some(stack.pop().unwrap().node)
}
