// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Box-drawing hierarchical tree node builder and renderer.

/// Represents a labeled node inside a printable tree hierarchy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    label: String,
    children: Vec<TreeNode>,
}

impl TreeNode {
    /// Creates a leaf tree node with the given label.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            children: Vec::new(),
        }
    }

    /// Appends a child node and returns `self` for chaining.
    pub fn child(mut self, node: TreeNode) -> Self {
        self.children.push(node);

        self
    }

    /// Renders this node and its descendants using box-drawing connectors.
    pub fn render(&self) -> String {
        let mut output = self.label.clone();
        let mut prefix = String::new();

        render_children(&self.children, &mut prefix, &mut output);

        output
    }
}

fn render_children(children: &[TreeNode], prefix: &mut String, output: &mut String) {
    let last_index = children.len().saturating_sub(1);

    for (index, child) in children.iter().enumerate() {
        let (connector, child_prefix) = if index == last_index {
            ("└── ", "    ")
        } else {
            ("├── ", "│   ")
        };

        output.push('\n');
        output.push_str(prefix);
        output.push_str(connector);
        output.push_str(&child.label);

        let saved_len = prefix.len();

        prefix.push_str(child_prefix);
        render_children(&child.children, prefix, output);
        prefix.truncate(saved_len);
    }
}

#[cfg(test)]
mod tests {
    use super::TreeNode;

    #[test]
    fn render_single_node_returns_label_only() {
        // Arrange.
        let root = TreeNode::new("root");

        // Act.
        let output = root.render();

        // Assert.
        assert_eq!(output, "root");
    }

    #[test]
    fn render_empty_label_returns_empty_string() {
        // Arrange.
        let root = TreeNode::new("");

        // Act.
        let output = root.render();

        // Assert.
        assert_eq!(output, "");
    }

    #[test]
    fn render_flat_children_uses_branch_and_last_connectors() {
        // Arrange.
        let root = TreeNode::new("Endpoint")
            .child(TreeNode::new("verb: MapGet"))
            .child(TreeNode::new("route: /items"));

        // Act.
        let output = root.render();

        // Assert.
        assert_eq!(output, "Endpoint\n├── verb: MapGet\n└── route: /items");
    }

    #[test]
    fn render_nested_children_draws_vertical_continuation_line() {
        // Arrange.
        let root = TreeNode::new("root")
            .child(TreeNode::new("first").child(TreeNode::new("leaf")))
            .child(TreeNode::new("second"));

        // Act.
        let output = root.render();

        // Assert.
        assert_eq!(output, "root\n├── first\n│   └── leaf\n└── second");
    }

    #[test]
    fn render_nested_under_last_child_uses_spaces_instead_of_bar() {
        // Arrange.
        let root = TreeNode::new("root")
            .child(TreeNode::new("first"))
            .child(TreeNode::new("last").child(TreeNode::new("leaf")));

        // Act.
        let output = root.render();

        // Assert.
        assert_eq!(output, "root\n├── first\n└── last\n    └── leaf");
    }
}
