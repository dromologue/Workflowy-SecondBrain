//! Path building for node display.
//! Builds hierarchical paths by following parent_id chains.

use std::collections::HashMap;
use crate::types::WorkflowyNode;

const MAX_SEGMENT_LEN: usize = 40;

/// Build a display path for a node by following parent_id links.
/// Returns a string like "Grandparent > Parent > Node".
pub fn build_node_path(node_id: &str, nodes: &[WorkflowyNode]) -> String {
    let node_map: HashMap<&str, &WorkflowyNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    build_node_path_with_map(node_id, &node_map)
}

/// Build path using a pre-built node map (more efficient for batch operations).
pub fn build_node_path_with_map(node_id: &str, node_map: &HashMap<&str, &WorkflowyNode>) -> String {
    let mut segments = Vec::new();
    let mut current_id = Some(node_id);
    let mut seen = std::collections::HashSet::new();

    while let Some(id) = current_id {
        if !seen.insert(id) {
            break; // Cycle protection
        }
        if let Some(node) = node_map.get(id) {
            let name = if node.name.is_empty() {
                "(untitled)".to_string()
            } else {
                truncate_segment(&node.name)
            };
            segments.push(name);
            current_id = node.parent_id.as_deref();
        } else {
            break;
        }
    }

    segments.reverse();
    segments.join(" > ")
}

/// Build a HashMap from a node slice for efficient lookups.
pub fn build_node_map(nodes: &[WorkflowyNode]) -> HashMap<&str, &WorkflowyNode> {
    nodes.iter().map(|n| (n.id.as_str(), n)).collect()
}

/// Truncate a path segment on a CHARACTER boundary, never a byte one.
///
/// `&s[..n]` panics when `n` lands inside a multi-byte character, and
/// Workflowy names carry en dashes, em dashes, curly quotes and emoji as a
/// matter of course. The twin connector found it on 2026-08-30 when a node
/// named "Journal distillation — week of 24–28 Aug 2026: …" put an en dash
/// across the cut and the process aborted. Every path-building tool shares
/// this helper, so the panic was reachable from all of them.
fn truncate_segment(s: &str) -> String {
    if s.len() <= MAX_SEGMENT_LEN {
        return s.to_string();
    }
    let mut end = (MAX_SEGMENT_LEN - 3).min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_node(id: &str, name: &str, parent_id: Option<&str>) -> WorkflowyNode {
        WorkflowyNode {
            id: id.to_string(),
            name: name.to_string(),
            parent_id: parent_id.map(String::from),
            ..Default::default()
        }
    }

    #[test]
    fn test_root_node_path() {
        let nodes = vec![make_node("a", "Root", None)];
        assert_eq!(build_node_path("a", &nodes), "Root");
    }

    #[test]
    fn test_nested_path() {
        let nodes = vec![
            make_node("a", "Grandparent", None),
            make_node("b", "Parent", Some("a")),
            make_node("c", "Child", Some("b")),
        ];
        assert_eq!(build_node_path("c", &nodes), "Grandparent > Parent > Child");
    }

    #[test]
    fn test_missing_parent() {
        let nodes = vec![make_node("c", "Orphan", Some("missing"))];
        assert_eq!(build_node_path("c", &nodes), "Orphan");
    }

    #[test]
    fn test_untitled_node() {
        let nodes = vec![make_node("a", "", None)];
        assert_eq!(build_node_path("a", &nodes), "(untitled)");
    }

    #[test]
    fn test_long_name_truncated() {
        let long_name = "A".repeat(50);
        let nodes = vec![make_node("a", &long_name, None)];
        let path = build_node_path("a", &nodes);
        assert!(path.len() <= MAX_SEGMENT_LEN);
        assert!(path.ends_with("..."));
    }

    /// A multi-byte character straddling the cut used to abort the process.
    /// Both shapes are exercised: an en dash and an emoji with a variation
    /// selector, each positioned so the byte cut falls inside it.
    #[test]
    fn truncate_segment_never_splits_a_character() {
        let keep = MAX_SEGMENT_LEN - 3;
        // En dash (3 bytes) starting one byte before the cut.
        let dash = format!("{}\u{2013}{}", "x".repeat(keep - 1), "tail".repeat(10));
        assert!(!dash.is_char_boundary(keep), "fixture must straddle the cut");
        let out = truncate_segment(&dash);
        assert!(out.ends_with("..."));
        assert!(out.len() <= MAX_SEGMENT_LEN);
        // Emoji (4 bytes) plus variation selector straddling the cut.
        let emoji = format!("{}\u{1F5C2}\u{FE0F}{}", "y".repeat(keep - 2), "tail".repeat(10));
        assert!(!emoji.is_char_boundary(keep), "fixture must straddle the cut");
        let out = truncate_segment(&emoji);
        assert!(out.ends_with("..."));
        // And through the public path builder, which is how callers reach it.
        let real = "Journal distillation \u{2014} week of 24\u{2013}28 Aug 2026: a long name";
        let nodes = vec![make_node("a", real, None)];
        assert!(build_node_path("a", &nodes).ends_with("..."));
    }

    #[test]
    fn test_nonexistent_node() {
        let nodes = vec![make_node("a", "Root", None)];
        assert_eq!(build_node_path("nonexistent", &nodes), "");
    }
}
