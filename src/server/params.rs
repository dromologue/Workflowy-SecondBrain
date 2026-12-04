//! Parameter structs for every MCP tool the server exposes.
//!
//! Pulled out of `server/mod.rs` on 2026-05-03 as part of the
//! architecture-review file split — the parameter definitions formed a
//! 564-line slab between the wrapper-trait impl and the first handler,
//! and putting them in their own file makes the tool surface readable
//! without scrolling through schema declarations.
//!
//! **Wrapper rule**: every `#[tool]`-annotated handler in `server/mod.rs`
//! takes its argument as `Parameters<XxxParams>` (where `Parameters<T>`
//! is the wrapper defined in the parent module). The `rmcp-macros 0.16`
//! `#[tool]` proc macro auto-discovers the parameter type by matching
//! the literal identifier `Parameters` on the last path segment — see
//! the long-form discussion in `principles-architecture.md` Principle 8.
//! Renaming this wrapper away from `Parameters` produces silent empty-
//! properties schemas at the wire and is pinned by
//! `parameter_bearing_tools_publish_non_empty_input_schema_properties`.

use rmcp::schemars::JsonSchema;
use serde::Deserialize;

use crate::types::{de_opt_position, NodeId, Position};
use crate::utils::lenient_int::{de_opt_string_or_int, de_string_or_int};


#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Search for nodes in Workflowy by text")]
pub struct SearchNodesParams {
    #[schemars(description = "Text query to search for in node names and descriptions")]
    pub query: String,
    #[schemars(description = "Maximum number of results to return (default: 20)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_results: Option<usize>,
    #[schemars(description = "Parent node ID to scope the search under")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth to search (default: 3). Increase for deeper searches in large trees")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    /// Mirror of `find_node`'s gate. Brief 2026-05-02 reported
    /// `search_nodes` with `parent_id: null` walking workspace root and
    /// timing out at 20 s on any non-trivial tree, with no recovery
    /// path. The fix is the same gate `find_node` already has: refuse
    /// unscoped walks by default, require an explicit opt-in.
    #[schemars(description = "Opt in to scanning from the workspace root when parent_id is omitted. Disabled by default because unscoped searches on large trees time out; pass parent_id to scope or set this true to accept the full walk.")]
    pub allow_root_scan: Option<bool>,
    /// 2026-05-03 eval-run finding: searches scoped under big subtrees
    /// (Distillations grew past the 10 000-node walk cap) reliably time
    /// out at the 20 s budget, even with `parent_id` set. The recovery
    /// path is the same one `find_node` already exposes: when the
    /// persistent name index covers the target, query it directly and
    /// skip the API walk entirely. Match is name-only (description
    /// content needs the live walk), and the index must be populated
    /// — call `build_name_index` first if it isn't.
    #[schemars(description = "Serve the query from the persistent name index instead of walking the tree. O(1) lookups, no walk-budget timeouts. Token-AND match over node names AND descriptions (every whitespace-delimited query term must appear, in any order); descriptions of nodes not walked since the last index rebuild may be absent, so a live walk remains authoritative. Defaults to false — a live walk; set true after `build_name_index` to bypass the 20 s subtree-fetch budget on huge subtrees.")]
    pub use_index: Option<bool>,
    #[schemars(description = "Index-first with live fallback: serve from the persistent name index when it answers, transparently fall through to the normal (scoped) walk when it has no hits or is empty. The recommended mode for warm-index deployments. Default: false")]
    pub prefer_index: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Get a specific node by its ID")]
pub struct GetNodeParams {
    #[schemars(description = "The node to retrieve: a UUID or short hash. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub node_id: NodeId,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Create a new node in Workflowy")]
pub struct CreateNodeParams {
    #[schemars(description = "The title/name of the new node")]
    pub name: String,
    #[schemars(description = "Optional description/note for the node")]
    pub description: Option<String>,
    /// Required, explicit destination (2026-06-16 host-coercion hardening).
    /// Pass the empty string `""` for the *deliberate* "workspace root"
    /// choice; pass a UUID / short hash to scope. Omitting the field or
    /// passing `null` is REJECTED at the wire with a field-named error —
    /// previously `null`/omit silently meant root, which let a host that
    /// stripped or coerced the parameter strand a write at the root
    /// undetected. The success message names the resolved parent so the
    /// caller can audit placement.
    #[schemars(description = "Required parent node ID (UUID or short hash). Pass empty string \"\" for workspace root; omitting or null is rejected. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub parent_id: NodeId,
    /// Sibling placement, sent as the API's `position` field, which it
    /// honours (measured 2026-12-04). A create with no position lands at the
    /// head of the parent.
    #[schemars(description = "Where the node goes among its siblings: \"top\", \"bottom\", or a 0-based index. Omit for the API default, which is the top.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    /// Deprecated alias kept for 3.0 callers: the API never honoured
    /// `priority`, so `priority: n` is read as `position: n`.
    #[schemars(description = "DEPRECATED alias for an integer `position` (the API discards `priority`; this server sends it as `position`). Refused when `position` is also supplied, and when negative.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub priority: Option<i32>,
    /// Node type, set directly rather than via a markdown prefix in `name`.
    /// The API also infers this from a `name` prefix (`# ` -> h1, `- [ ]` ->
    /// todo, ` ``` ` -> code-block, `> ` -> quote-block); this parameter is
    /// the explicit form. Canonical name `layout_mode` (the API's own field
    /// is `layoutMode`); `layout` is accepted as an alias for 2.x callers.
    /// Invalid values are rejected at the handler before any write.
    #[serde(default, alias = "layout")]
    #[schemars(description = "Optional node type: bullets | todo | h1 | h2 | h3 | code-block | quote-block, sent as the API's layoutMode. Accepts `layout` as an alias. The API also infers a type from a markdown prefix in the name.")]
    pub layout_mode: Option<String>,
    /// Optional best-effort idempotency key. Supply a stable, caller-generated
    /// token (e.g. a UUID) to make a retry of THIS create safe: if the same
    /// key was already used for a successful create within the server's
    /// retention window, the call returns the original node instead of writing
    /// a duplicate. Covers retry-after-success and retry-after-fail-before-write;
    /// does NOT cover an ambiguous timeout after the write was sent (the server
    /// never saw the success to record it) — there, read back before retrying.
    /// Server-process-scoped: not shared with the `wflow-do` CLI (a one-shot
    /// process has no prior call to dedupe against).
    #[schemars(description = "Optional best-effort idempotency key (a stable caller-generated token). A repeated key replays the original create instead of writing a duplicate, within the server's retention window. Does not cover an ambiguous post-write timeout — read back before retrying in that case.")]
    pub idempotency_key: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Edit an existing node's name or description")]
pub struct EditNodeParams {
    #[schemars(description = "The UUID of the node to edit")]
    pub node_id: NodeId,
    #[schemars(description = "New name for the node (leave empty to keep current)")]
    pub name: Option<String>,
    #[schemars(description = "New description for the node (leave empty to keep current)")]
    pub description: Option<String>,
    /// Change the node's type. Sent in its own POST, so it cannot clobber
    /// the name or note.
    #[serde(default, alias = "layout")]
    #[schemars(description = "New node type: bullets | todo | h1 | h2 | h3 | code-block | quote-block. Accepts `layout` as an alias.")]
    pub layout_mode: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Delete a node from Workflowy")]
pub struct DeleteNodeParams {
    #[schemars(description = "The UUID of the node to delete")]
    pub node_id: NodeId,
    /// Optional name-echo guard. When supplied, the server fetches the
    /// resolved node and refuses the delete unless its current name (trimmed)
    /// equals this string. Defends the irreversible-delete path against a
    /// host that coerces a null/placeholder `node_id` to a plausible-but-
    /// unintended UUID: the coerced node's name won't match the echo, so the
    /// delete is refused with a typed error instead of destroying the wrong
    /// node. Omit to skip the check (back-compatible).
    #[serde(default)]
    #[schemars(description = "Optional safety echo: the current name of the node you intend to delete. If set and it does not match the resolved node's name, the delete is refused. Use this on every delete where the node_id was resolved indirectly.")]
    pub expect_name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Toggle a node's completion state. Replaces the tag-based completion workaround documented in the wflow skill — `#done` markers no longer need to be applied as a substitute for native completion.")]
pub struct CompleteNodeParams {
    #[schemars(description = "The UUID of the node to mark complete or uncomplete")]
    pub node_id: NodeId,
    #[schemars(description = "Target completion state. Default true (mark complete); pass false to uncomplete a previously-completed node.")]
    pub completed: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Move a node to a new parent")]
pub struct MoveNodeParams {
    #[schemars(description = "The UUID of the node to move")]
    pub node_id: NodeId,
    #[schemars(description = "The new parent: a UUID or short hash. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub new_parent_id: NodeId,
    /// Placement under the new parent, sent as the API's `position` field.
    /// Honoured within the same parent too (measured 2026-12-04), so this
    /// is a reliable in-place reorder for a single node.
    #[schemars(description = "Where the node goes among its new siblings: \"top\", \"bottom\", or the 0-based index it should occupy after the move. Honoured within the same parent too. Omit for the API default.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    #[schemars(description = "DEPRECATED alias for an integer `position` (the API discards `priority`; this server sends it as `position`). Refused when `position` is also supplied, and when negative.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub priority: Option<i32>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Get all children of a node")]
pub struct GetChildrenParams {
    /// Parent node ID. Omit OR set to `null` to list the workspace root's
    /// top-level nodes. Both forms are accepted because some MCP clients
    /// send `{}` for missing fields and others send `{"node_id": null}`;
    /// previously the latter intermittently surfaced "Tool execution
    /// failed" while the former returned the root listing.
    ///
    /// Accepts the alias `parent_id` because every other tool in this
    /// server that scopes to a parent uses that name. Brief 2026-05-02
    /// pinned the "list_children intermittently returns workspace root"
    /// symptom to callers (correctly) sending `parent_id`, which serde
    /// silently dropped before `deny_unknown_fields` was wired in.
    #[serde(default, alias = "parent_id")]
    #[schemars(description = "Parent node ID (UUID or short hash). Omit OR pass null to list the workspace root's top-level nodes. Accepts `parent_id` as an alias. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub node_id: Option<NodeId>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Search nodes by tag")]
pub struct TagSearchParams {
    #[schemars(description = "Tag to search for (e.g. '#project' or '@person')")]
    pub tag: String,
    #[schemars(description = "Maximum results to return (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_results: Option<usize>,
    #[schemars(description = "Parent node ID to scope the search under")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth to search (default: 3)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Match tags against the persistent name index (names + descriptions) instead of walking the tree. No walk budget; misses nodes not yet indexed. Default: false")]
    pub use_index: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Insert content as hierarchical nodes from indented text")]
pub struct InsertContentParams {
    /// Parent node ID. Omit OR set to `null` to insert at the workspace
    /// root — both behave the same. Failure-report 2026-05-03: until
    /// Required, explicit destination (2026-06-16 host-coercion hardening).
    /// Pass the empty string `""` for the deliberate "workspace root"
    /// choice; pass a UUID / short hash to scope. Omitting or `null` is
    /// REJECTED at the wire with a field-named error.
    ///
    /// History: 2026-05-04 this field was relaxed from a non-optional
    /// `NodeId` to `Option<NodeId>` because a caller passing `null` hit a
    /// schema error while `create_node` et al. accepted null — the
    /// asymmetry drove a low success rate. The 2026-06-16 hardening
    /// re-tightens ALL four write tools together (create_node,
    /// batch_create_nodes, insert_content, create_mirror) to required
    /// `NodeId` with `""`-means-root, so the surfaces stay symmetric AND
    /// the null/stripped-parameter misroute is closed.
    #[schemars(description = "Required parent node ID to insert content under (UUID or short hash). Pass empty string \"\" for workspace root; omitting or null is rejected. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub parent_id: NodeId,
    #[schemars(description = "Content in 2-space indented text format. Each line becomes a node, indentation creates hierarchy")]
    pub content: String,
    /// Where the inserted group goes under `parent_id`. Every line is
    /// created with an explicit position so the content lands in input
    /// order whichever is chosen; nested lines always append under the node
    /// this call created for them.
    #[schemars(description = "Where the inserted top-level lines go under parent_id: \"bottom\" (default: after the existing children, so a chunked or resumed insert continues in order), \"top\" (at the head, in input order), or a 0-based index to start at. Content always lands in input order.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Get the full tree under a node")]
pub struct GetSubtreeParams {
    #[schemars(description = "The UUID of the root node")]
    pub node_id: NodeId,
    #[schemars(description = "Maximum depth to traverse (default: unlimited)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Find a node by name with match mode support")]
pub struct FindNodeParams {
    #[schemars(description = "Name of the node to find")]
    pub name: String,
    #[schemars(description = "Match mode: 'exact' (default), 'contains', or 'starts_with'")]
    pub match_mode: Option<String>,
    #[schemars(description = "1-based selection index when multiple matches exist")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub selection: Option<usize>,
    #[schemars(description = "Parent node ID to scope the search under")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth to search (default: 3)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Opt in to scanning from the workspace root when parent_id is omitted. Disabled by default because unscoped contains-searches on large trees time out; use sparingly, or build a name index first with build_name_index")]
    pub allow_root_scan: Option<bool>,
    #[schemars(description = "Serve results from the opportunistic name index when it has data instead of walking the tree. Safe for stable names; will miss recently-created nodes not yet indexed. Default: false")]
    pub use_index: Option<bool>,
    #[schemars(description = "Index-first with live fallback: serve from the persistent name index when it answers, transparently fall through to the normal (scoped) walk when it has no hits or is empty. The recommended mode for warm-index deployments. Default: false")]
    pub prefer_index: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Search for a target node and insert content under it, or insert under a named target directly")]
pub struct SmartInsertParams {
    /// Exactly one of `search_query` and `target_id`.
    #[schemars(description = "Search text to find the target node. Exactly one of search_query and target_id is required.")]
    pub search_query: Option<String>,
    /// Skip the search and insert under this node or target key. Lets a
    /// caller write to `today` or `inbox` in one call.
    #[serde(default)]
    #[schemars(description = "Insert under this node instead of searching: a UUID, a short hash, or a Workflowy target key (inbox, today, tomorrow, next_week, calendar, YYYY, YYYY-MM, YYYY-MM-DD, or a custom key from list_targets). Exactly one of search_query and target_id is required.")]
    pub target_id: Option<NodeId>,
    #[schemars(description = "Content in 2-space indented text format to insert")]
    pub content: String,
    #[schemars(description = "1-based selection index when multiple matches exist")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub selection: Option<usize>,
    /// Was a free-form string the handler never read, so every
    /// smart_insert landed reversed at the head whatever was passed. Now the
    /// same placement `insert_content` takes.
    #[schemars(description = "Where the inserted lines go under the target: \"bottom\" (default), \"top\", or a 0-based index. Content always lands in input order.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    #[schemars(description = "Maximum tree depth to search (default: 3)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Daily review: overdue items, upcoming deadlines, and recent changes in one call")]
pub struct DailyReviewParams {
    #[schemars(description = "Optional root node ID to scope the review")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Max overdue items to return (default: 10)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub overdue_limit: Option<usize>,
    #[schemars(description = "Days ahead to look for upcoming items (default: 7)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub upcoming_days: Option<usize>,
    #[schemars(description = "Days back to look for recent changes (default: 1)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub recent_days: Option<usize>,
    #[schemars(description = "Max pending todos to return (default: 20)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub pending_limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Nodes CREATED in a time window, grouped under the roots that contain them, from one bulk export of the whole tree")]
pub struct CreatedSinceParams {
    #[schemars(description = "Look back this many days from now (default 7). Ignored when since_unix_seconds is supplied.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub days: Option<i64>,
    #[schemars(description = "Window start, unix seconds (the API's own unit; a millisecond value is recognised by its size). Overrides days.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub since_unix_seconds: Option<i64>,
    #[schemars(description = "Optional exclusive window end, unix seconds. Omit for now.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub until_unix_seconds: Option<i64>,
    #[schemars(description = "Node ids (UUID or short hash) to group the answer under. Omit for the whole tree as one group. A root not in the tree read is reported present:false, never as an empty list.")]
    pub root_ids: Option<Vec<NodeId>>,
    #[schemars(description = "Most entries listed per root (default 200). added_count always gives the full number.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Get recently modified nodes within a time window")]
pub struct GetRecentChangesParams {
    #[schemars(description = "Number of days to look back (default: 7)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub days: Option<usize>,
    #[schemars(description = "Optional root node ID to scope the search")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Include completed items (default: true)")]
    pub include_completed: Option<bool>,
    #[schemars(description = "Maximum results (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "List overdue items sorted by most overdue first")]
pub struct ListOverdueParams {
    #[schemars(description = "Optional root node ID to scope the search")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Include completed items (default: false)")]
    pub include_completed: Option<bool>,
    #[schemars(description = "Maximum results (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "List items with upcoming due dates")]
pub struct ListUpcomingParams {
    #[schemars(description = "Days ahead to look (default: 14)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub days: Option<usize>,
    #[schemars(description = "Optional root node ID to scope the search")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Include items without due dates (default: false)")]
    pub include_no_due_date: Option<bool>,
    #[schemars(description = "Maximum results (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Get project summary with stats, tags, and recent changes")]
pub struct GetProjectSummaryParams {
    #[schemars(description = "Root node ID of the project")]
    pub node_id: NodeId,
    #[schemars(description = "Include tag and assignee counts (default: true)")]
    pub include_tags: Option<bool>,
    #[schemars(description = "Days back for recently modified list (default: 7)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub recently_modified_days: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Find all nodes that contain a Workflowy link to a given node")]
pub struct FindBacklinksParams {
    #[schemars(description = "The node ID to find backlinks for")]
    pub node_id: NodeId,
    #[schemars(description = "Maximum results (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 3)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Parent node ID to scope the walk under. Without it the walk starts at the workspace root, which truncates on large trees and silently misses backlinks — scope it, or set use_index=true.")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Scan the persistent name index (names + descriptions) instead of walking the tree. No walk budget, covers everything ever indexed; misses nodes not yet walked/reindexed. Default: false")]
    pub use_index: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "List todo items with optional filtering")]
pub struct ListTodosParams {
    #[schemars(description = "Parent node ID to scope todos under")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Filter: 'all', 'pending', or 'completed' (default: 'all')")]
    pub status: Option<String>,
    #[schemars(description = "Optional text search within todos")]
    pub query: Option<String>,
    #[schemars(description = "Maximum results (default: 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Deep-copy a node and its subtree to a new location")]
pub struct DuplicateNodeParams {
    #[schemars(description = "The node ID to duplicate")]
    pub node_id: NodeId,
    #[schemars(description = "Parent node ID for the copy")]
    pub target_parent_id: NodeId,
    #[schemars(description = "Include children (default: true)")]
    pub include_children: Option<bool>,
    #[schemars(description = "Prefix to add to the root node name")]
    pub name_prefix: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Copy a template node with {{variable}} substitution")]
pub struct CreateFromTemplateParams {
    #[schemars(description = "Template node ID to copy from")]
    pub template_node_id: NodeId,
    #[schemars(description = "Parent node ID to insert the copy under")]
    pub target_parent_id: NodeId,
    #[schemars(description = "Variables for {{key}} substitution as JSON object")]
    pub variables: Option<std::collections::HashMap<String, String>>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Apply an operation to all nodes matching a filter")]
pub struct BulkUpdateParams {
    #[schemars(description = "Text search filter")]
    pub query: Option<String>,
    #[schemars(description = "Filter by tag (e.g. 'urgent')")]
    pub tag: Option<String>,
    #[schemars(description = "Root node ID to scope the filter")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Status filter: 'all', 'pending', 'completed' (default: 'all')")]
    pub status: Option<String>,
    #[schemars(description = "Operation: 'complete', 'uncomplete', 'delete', 'add_tag', 'remove_tag'. `complete`/`uncomplete` toggle native Workflowy completion state via `client.set_completion`; same code path as the single-node `complete_node` tool.")]
    pub operation: String,
    #[schemars(description = "Tag value for add_tag/remove_tag operations")]
    pub operation_tag: Option<String>,
    #[schemars(description = "Preview only, no mutations (default: false)")]
    pub dry_run: Option<bool>,
    #[schemars(description = "Safety limit on affected nodes (default: 20)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Maximum tree depth to search (default: 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Convert markdown to Workflowy-compatible indented text format")]
pub struct ConvertMarkdownParams {
    #[schemars(description = "Markdown content to convert")]
    pub markdown: String,
    #[schemars(description = "If true, only return stats without converting (default: false)")]
    pub analyze_only: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, Default, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Quick diagnostic: verify Workflowy API reachability without a tree walk")]
pub struct HealthCheckParams {}

#[derive(Debug, Deserialize, JsonSchema, Default, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Extended diagnostic: liveness plus in-flight workload, last-request latency, tree-size estimate, and upstream rate-limit headers")]
pub struct WorkflowyStatusParams {}

#[derive(Debug, Deserialize, JsonSchema, Default, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Cancel any in-flight tree walks. Future calls are unaffected")]
pub struct CancelAllParams {}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Return recent tool invocations from the in-memory ring buffer")]
pub struct GetRecentToolCallsParams {
    #[schemars(description = "Maximum number of entries to return (default: 50, max bounded by buffer capacity)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
    #[schemars(description = "Only return entries finished at or after this unix-millis timestamp")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub since_unix_ms: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "One create operation in a batch")]
pub struct BatchCreateOpParams {
    #[schemars(description = "Name (text content) of the new node")]
    pub name: String,
    #[schemars(description = "Optional note/description for the new node")]
    pub description: Option<String>,
    /// Required, explicit destination (2026-06-16 host-coercion hardening).
    /// Pass empty string `""` for workspace root; UUID / short hash to
    /// scope. Omitting or `null` is rejected at the wire with a
    /// field-named error.
    #[schemars(description = "Required parent node ID (UUID or short hash). Pass empty string \"\" for workspace root; omitting or null is rejected. May also be a Workflowy target key the API resolves: inbox, today, tomorrow, next_week, calendar, a date (YYYY, YYYY-MM, YYYY-MM-DD), or a custom key from list_targets.")]
    pub parent_id: NodeId,
    #[serde(default, alias = "layout")]
    #[schemars(description = "Optional node type: bullets | todo | h1 | h2 | h3 | code-block | quote-block, sent as the API's layoutMode. Accepts `layout` as an alias. The API also infers a type from a markdown prefix in the name.")]
    pub layout_mode: Option<String>,
    #[schemars(description = "Where the node goes among its siblings: \"top\", \"bottom\", or a 0-based index. Omit for the API default, which is the top. Operations run concurrently, so for an ordered run of siblings use explicit indices or \"bottom\" with insert_content instead.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    #[schemars(description = "DEPRECATED alias for an integer `position` (the API discards `priority`; this server sends it as `position`). Refused when `position` is also supplied, and when negative.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub priority: Option<i32>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Create many nodes in one call. Operations run with bounded concurrency; results are returned in input order with per-operation status.")]
pub struct BatchCreateNodesParams {
    #[schemars(description = "List of create operations to apply")]
    pub operations: Vec<BatchCreateOpParams>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "One read operation in a read_batch call.")]
pub struct ReadBatchOpParams {
    #[schemars(description = "Operation kind: get_node | list_children | get_subtree")]
    pub op: String,
    /// Required for `get_node` and `get_subtree`. For `list_children` the
    /// field is optional / nullable — omit (or pass `null`) to list the
    /// workspace root's top-level nodes, matching the bare `list_children`
    /// semantics.
    #[schemars(description = "Target node ID (UUID or short hash). Required for get_node and get_subtree; optional for list_children (omit/null = workspace root).")]
    pub node_id: Option<NodeId>,
    #[schemars(description = "Maximum depth to traverse (get_subtree only; defaults to 5).")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Run many reads in one call (get_node / list_children / get_subtree). Operations are dispatched in input order; results carry per-operation status. The operations-array wrapper inherits the same host-encoding resilience that batch_create_nodes already gives writes — a UUID inside an operation object survives the same hosts that strip bare-string node_id parameters.")]
pub struct ReadBatchParams {
    #[schemars(description = "List of read operations to apply, in order.")]
    pub operations: Vec<ReadBatchOpParams>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "One operation inside a transaction. `op` is one of: create, edit, delete, move, complete, uncomplete.")]
pub struct TransactionOpParams {
    #[schemars(description = "Operation kind: create | edit | delete | move | complete | uncomplete")]
    pub op: String,
    /// For create: parent_id and name (required), description/position (optional).
    /// For edit: node_id (required), name and/or description.
    /// For delete: node_id (required).
    /// For move: node_id, new_parent_id (required), position (optional).
    /// For complete / uncomplete: node_id (required).
    #[schemars(description = "Node ID — required for edit, delete, and move operations")]
    pub node_id: Option<NodeId>,
    #[schemars(description = "Parent node ID — required for create, ignored for others. May be a Workflowy target key (inbox, today, YYYY-MM-DD, …).")]
    pub parent_id: Option<NodeId>,
    #[schemars(description = "Target parent ID — required for move operations. May be a Workflowy target key (inbox, today, YYYY-MM-DD, …). The node being moved may not.")]
    pub new_parent_id: Option<NodeId>,
    #[schemars(description = "Name field — required for create, optional for edit")]
    pub name: Option<String>,
    #[schemars(description = "Description/note — optional for create and edit")]
    pub description: Option<String>,
    #[schemars(description = "Placement for create and move: \"top\", \"bottom\", or a 0-based index. Optional; ignored for other ops.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    #[schemars(description = "DEPRECATED alias for an integer `position` (the API discards `priority`; this server sends it as `position`). Refused when `position` is also supplied, and when negative.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub priority: Option<i32>,
    /// Optional name-echo guard for `delete` ops only (ignored otherwise).
    /// Mirrors `delete_node.expect_name`: when set, the delete step refuses
    /// unless the target's current name matches.
    #[serde(default)]
    #[schemars(description = "For delete ops: optional safety echo of the node's current name. If set and it does not match, the delete (and the whole transaction) is refused and rolled back.")]
    pub expect_name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Apply a sequence of create/edit/delete/move operations with best-effort atomicity. Operations run sequentially (so dependencies resolve in order); on first failure the server replays inverse operations to roll back what already succeeded. True atomicity is not possible without upstream transaction support — this is a best-effort wrapper around per-op rollback.")]
pub struct TransactionParams {
    #[schemars(description = "Operations to apply, in execution order")]
    pub operations: Vec<TransactionOpParams>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Return the canonical hierarchical path from root to node")]
pub struct PathOfParams {
    #[schemars(description = "Node ID (full UUID or 12-char short hash)")]
    pub node_id: NodeId,
    #[schemars(description = "Maximum ancestors to walk (default 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Apply a single tag to many nodes in one call")]
pub struct BulkTagParams {
    #[schemars(description = "List of node IDs to tag")]
    pub node_ids: Vec<NodeId>,
    #[schemars(description = "Tag to apply (without leading #)")]
    pub tag: String,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Place a set of nodes in a specific order under a given parent. Each entry in `node_ids` becomes the next sibling under `parent_id`, in the order given. Nodes not currently under `parent_id` are reparented as a side effect — the call is a reorder primitive built on `move_node`, not a sibling-only assertion. The orchestration walks the desired list in reverse and moves each node to `position: \"top\"`, so the final state is the requested order at the head of the parent's children, regardless of how many other siblings the parent already has. To move a single node to a given index, `move_node` with `position` is enough.")]
pub struct ReorderNodesParams {
    #[schemars(description = "Parent under which the listed nodes will be ordered. Required: the call refuses to guess. Pass a UUID or 12-char short hash.")]
    pub parent_id: NodeId,
    #[schemars(description = "Desired order, head-first. The 0th entry will be the first child of `parent_id`; the last entry will appear after every other id in this list (other siblings of `parent_id` are pushed after the listed nodes). Must be non-empty; duplicates are rejected; capped at `defaults::MAX_REORDER_NODES` (200).")]
    pub node_ids: Vec<NodeId>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Cheap incremental check: did this node change after the given timestamp?")]
pub struct SinceParams {
    #[schemars(description = "Node ID (full UUID or 12-char short hash)")]
    pub node_id: NodeId,
    #[schemars(description = "Threshold timestamp: unix milliseconds or unix seconds (values at or above 1e11 are read as milliseconds). Returns whether the node's modifiedAt (unix seconds) is at or after it.")]
    #[serde(deserialize_with = "de_string_or_int")]
    pub timestamp_unix_ms: i64,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Find nodes that combine a tag with a path-prefix filter")]
pub struct FindByTagAndPathParams {
    #[schemars(description = "Tag to match (without leading #)")]
    pub tag: String,
    #[schemars(description = "Path prefix to match against the > -separated hierarchical path")]
    pub path_prefix: String,
    #[schemars(description = "Optional scope root; defaults to workspace root")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth (default 5)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Maximum results (default 50)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Resolve a hierarchical path of node names to its UUID by walking each level — fast on huge trees because it costs one API call per path segment, not a full tree walk")]
pub struct NodeAtPathParams {
    #[schemars(description = "Path segments from the start parent to the target. E.g. ['Areas', 'Personal', 'Opportunities', 'Nedbank']. Each segment is matched case-insensitively against children's names with HTML stripped. Whitespace is trimmed. Use this when you know where a node lives but not its UUID — far faster than search_nodes on large workspaces.")]
    pub path: Vec<String>,
    #[schemars(description = "Optional starting parent. Default: workspace root. Pass a known UUID or short hash to skip leading segments and shave API calls.")]
    pub start_parent_id: Option<NodeId>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Resolve a Workflowy internal link or short hash to its full node info — purpose-built for the 'I have a Workflowy URL, give me the node' workflow")]
pub struct ResolveLinkParams {
    #[schemars(description = "Workflowy URL fragment or short hash. Accepts: full URLs ('https://workflowy.com/#/c4ae1944b67e'), bare 12-char URL-suffix hashes ('c4ae1944b67e'), 8-char doc-form prefixes ('c4ae1944'), or full UUIDs (in which case it just looks up node info).")]
    pub link: String,
    #[schemars(description = "Optional parent path to scope the resolution walk under, as a list of node names from root. E.g. ['Areas', 'Personal']. Resolved via node_at_path internally; the resolution walk runs only inside that subtree, which is dramatically faster than a full-workspace walk on big trees.")]
    pub search_parent_path: Option<Vec<String>>,
    #[schemars(description = "Alternative to search_parent_path: a parent UUID or short hash directly. Ignored if search_parent_path is also provided.")]
    pub search_parent_id: Option<NodeId>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Export a subtree as OPML, Markdown, or JSON for backup or external processing")]
pub struct ExportSubtreeParams {
    #[schemars(description = "Root of the subtree to export")]
    pub node_id: NodeId,
    #[schemars(description = "Output format: opml | markdown | json")]
    pub format: String,
    #[schemars(description = "Maximum tree depth (default 10)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Mirror a canonical node under a new parent. By default (native=true) this creates a NATIVE Workflowy mirror: one node shown in two places, so an edit through either changes both and nothing can drift. native=false keeps the note convention: a copy carrying `mirror_of: <canonical_uuid>`, with `canonical_of: <pillar>` written to the canonical when `pillar` is supplied, which `audit_mirrors` classifies. The response carries `mode` (native | convention) and `scope_resolved`; pass `dry_run=true` to preview without writing.")]
pub struct CreateMirrorParams {
    #[schemars(description = "UUID or short hash of the canonical node to mirror. The mirror's name is copied verbatim from this node at creation time.")]
    pub canonical_node_id: NodeId,
    /// Required, explicit destination (2026-06-16 host-coercion hardening).
    /// Pass empty string `""` for workspace root; UUID / short hash to
    /// scope. Omitting or `null` is rejected at the wire with a
    /// field-named error. The response's `scope_resolved` field names what
    /// the server actually resolved.
    #[schemars(description = "Required parent under which the mirror should appear (UUID or short hash). Pass empty string \"\" for workspace root (convention mirrors only; a native mirror needs a real parent); omitting or null is rejected.")]
    pub target_parent_id: NodeId,
    /// 3.0: native mirrors reached production, so they are the default. A
    /// native mirror cannot drift; the convention is kept for callers that
    /// rely on `mirror_of:` notes and the `audit_mirrors` classifications.
    #[schemars(description = "Create a native Workflowy mirror (default true). Pass false for the convention-based copy with a `mirror_of:` note.")]
    pub native: Option<bool>,
    #[schemars(description = "Where the mirror goes among its new siblings: \"top\" (default) or \"bottom\"; a convention mirror also takes a 0-based index.")]
    #[serde(default, deserialize_with = "de_opt_position")]
    pub position: Option<Position>,
    #[schemars(description = "DEPRECATED alias for an integer `position` (the API discards `priority`; this server sends it as `position`). Refused when `position` is also supplied, and when negative.")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub priority: Option<i32>,
    #[schemars(description = "Convention mirrors only (native=false): optional pillar token (opaque, e.g. 'lead', 'build') to write to the canonical's `canonical_of:` marker if it lacks one. Refused with native=true. If the canonical already has a canonical_of marker it is never overwritten.")]
    pub pillar: Option<String>,
    /// 2026-05-09 failure-report addition: when batching mirror passes
    /// across a synthesis the caller wants to verify resolution before
    /// committing eight writes. `dry_run=true` resolves canonical_id +
    /// target_parent_id, looks up the canonical's name, decides whether
    /// the optional pillar would annotate, and returns that envelope —
    /// no mutation, no side effects.
    #[schemars(description = "Resolve canonical and target without writing. Default false. When true the server returns the would-be mirror name, target_parent_id, and pillar-annotation decision; nothing is created and no canonical is annotated. Pair with the production call once the resolved scope is verified.")]
    pub dry_run: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Remove a native Workflowy mirror; the origin and any other mirrors are untouched")]
pub struct RemoveMirrorParams {
    /// The mirror node, never the origin. Deliberately a plain node id: a
    /// target key is refused here as on every destructive target.
    #[schemars(description = "The mirror node's id (UUID or short hash): the `mirror_id` create_mirror returned, or an id from an origin's `data.mirror.mirror_ids`. Not the origin.")]
    pub mirror_id: NodeId,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "List the target keys Workflowy accepts in place of a node id")]
pub struct ListTargetsParams {}

/// Parameters for `audit_mirrors`. Defaults `root_id` to the user's
/// Distillations subtree (the only place the mirror convention is
/// applied today). `max_depth` is bounded by the standard subtree-walk
/// budget; deeper trees return partial results with a truncation flag.
#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Audit canonical_of/mirror_of markers across a subtree per the wflow Mirror Discipline convention")]
pub struct AuditMirrorsParams {
    #[schemars(description = "Root of the audit. Default when omitted: the WORKFLOWY_REVIEW_ROOT env node (errors asking for an explicit root_id if that env var is unset).")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth (default 8)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Chunked walk: list root's direct children and walk each separately, then aggregate. Avoids the 10 000-node walk cap on large subtrees. Defaults to true when root_id is omitted (the default env scope), false when an explicit root is supplied. Pass true to force chunking for any scope; pass false to opt out.")]
    pub chunked: Option<bool>,
    #[schemars(description = "Widen canonical resolution beyond the walked scope by consulting the persistent name index. Mirror Discipline is built around cross-pillar references, so a canonical living outside the walk is the normal case rather than a fault. Defaults to true. Set false to restore the legacy in-scope-only classifier (any cross-scope mirror will then classify as BROKEN).")]
    pub cross_scope_resolve: Option<bool>,
}

/// Parameters for `review`. Same scoping shape as `audit_mirrors`.
/// `days_stale` defaults to 90 — cross-pillar concept maps with no
/// edits in that window are surfaced for re-read.
#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Surface revisit-due, multi-pillar, stale, and recently-cited content under a subtree")]
pub struct ReviewParams {
    #[schemars(description = "Root of the review. Default when omitted: the WORKFLOWY_REVIEW_ROOT env node (errors asking for an explicit root_id if that env var is unset).")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth (default 8)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Days without edit before a cross-pillar map is reported stale (default 90)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub days_stale: Option<i64>,
}

#[derive(Debug, Deserialize, JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Populate the opportunistic name index by walking a subtree")]
pub struct BuildNameIndexParams {
    #[schemars(description = "Root node to start the walk from. Omit with allow_root_scan=true to walk the workspace root (expensive on large trees)")]
    pub root_id: Option<NodeId>,
    #[schemars(description = "Maximum tree depth to walk (default: 10)")]
    #[serde(default, deserialize_with = "de_opt_string_or_int")]
    pub max_depth: Option<usize>,
    #[schemars(description = "Opt in to an unscoped walk when root_id is omitted. Refused by default")]
    pub allow_root_scan: Option<bool>,
}

#[cfg(test)]
mod tests {
    //! Wire-level pins for the 2026-06-24 Cowork-host stringified-integer
    //! quirk: integer params arrive serialised as JSON strings. Every integer
    //! MCP parameter routes through `lenient_int` so `"3100"` and `3100` reach
    //! the handler as the same value, and `""` / `null` / omission map to
    //! `None`. These tests exercise the actual param structs (not the helper
    //! in isolation) so a field that loses its `deserialize_with` attribute
    //! fails the build.
    use super::*;

    #[test]
    fn create_node_priority_accepts_stringified_int() {
        // The exact incident shape: create_node priority="3100".
        let from_str: CreateNodeParams =
            serde_json::from_str(r#"{"name":"n","parent_id":"","priority":"3100"}"#).unwrap();
        let from_int: CreateNodeParams =
            serde_json::from_str(r#"{"name":"n","parent_id":"","priority":3100}"#).unwrap();
        assert_eq!(from_str.priority, Some(3100));
        assert_eq!(from_str.priority, from_int.priority);
    }

    /// `position` takes the edges, a JSON integer, or the stringified
    /// integer the Cowork host sends; anything else fails AT THE WIRE, so a
    /// bad placement can never reach a write.
    #[test]
    fn position_params_accept_edges_and_indices_and_refuse_the_rest() {
        let top: CreateNodeParams =
            serde_json::from_str(r#"{"name":"n","parent_id":"","position":"top"}"#).unwrap();
        assert_eq!(top.position, Some(Position::Top));
        let idx: MoveNodeParams =
            serde_json::from_str(r#"{"node_id":"a","new_parent_id":"b","position":2}"#).unwrap();
        assert_eq!(idx.position, Some(Position::Index(2)));
        let stringified: InsertContentParams =
            serde_json::from_str(r#"{"parent_id":"","content":"x","position":"3"}"#).unwrap();
        assert_eq!(stringified.position, Some(Position::Index(3)));
        let omitted: InsertContentParams =
            serde_json::from_str(r#"{"parent_id":"","content":"x"}"#).unwrap();
        assert_eq!(omitted.position, None);
        for bad in [r#""middle""#, "-1", "1.5", "true"] {
            let raw = format!(r#"{{"name":"n","parent_id":"","position":{}}}"#, bad);
            assert!(
                serde_json::from_str::<CreateNodeParams>(&raw).is_err(),
                "position {} must be refused at the wire",
                bad
            );
        }
    }

    #[test]
    fn get_subtree_max_depth_accepts_stringified_int() {
        // The exact incident shape: get_subtree max_depth="2".
        let from_str: GetSubtreeParams =
            serde_json::from_str(r#"{"node_id":"abc","max_depth":"2"}"#).unwrap();
        let from_int: GetSubtreeParams =
            serde_json::from_str(r#"{"node_id":"abc","max_depth":2}"#).unwrap();
        assert_eq!(from_str.max_depth, Some(2));
        assert_eq!(from_str.max_depth, from_int.max_depth);
    }

    #[test]
    fn optional_int_empty_string_null_and_omitted_map_to_none() {
        let empty: GetSubtreeParams =
            serde_json::from_str(r#"{"node_id":"abc","max_depth":""}"#).unwrap();
        let null: GetSubtreeParams =
            serde_json::from_str(r#"{"node_id":"abc","max_depth":null}"#).unwrap();
        let omitted: GetSubtreeParams = serde_json::from_str(r#"{"node_id":"abc"}"#).unwrap();
        assert_eq!(empty.max_depth, None);
        assert_eq!(null.max_depth, None);
        assert_eq!(omitted.max_depth, None);
    }

    #[test]
    fn required_timestamp_accepts_stringified_int() {
        // SinceParams::timestamp_unix_ms is the one required (non-Option) int.
        let from_str: SinceParams =
            serde_json::from_str(r#"{"node_id":"abc","timestamp_unix_ms":"1700000000000"}"#)
                .unwrap();
        let from_int: SinceParams =
            serde_json::from_str(r#"{"node_id":"abc","timestamp_unix_ms":1700000000000}"#).unwrap();
        assert_eq!(from_str.timestamp_unix_ms, 1_700_000_000_000);
        assert_eq!(from_str.timestamp_unix_ms, from_int.timestamp_unix_ms);
    }

    #[test]
    fn lenient_int_does_not_weaken_deny_unknown_fields() {
        // Adding #[serde(default, ...)] to int fields must not open the struct
        // to unknown fields — deny_unknown_fields still applies.
        let err = serde_json::from_str::<GetSubtreeParams>(
            r#"{"node_id":"abc","max_depth":"2","bogus":1}"#,
        );
        assert!(err.is_err(), "deny_unknown_fields must still reject typos");
    }
}

