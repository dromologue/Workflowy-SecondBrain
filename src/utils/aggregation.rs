//! Shared aggregation helpers for tree-walk results.
//!
//! Both the MCP server's tool handlers (`src/server/mod.rs`) and the
//! `wflow-do` CLI (`src/bin/wflow_do.rs`) compute the same shapes from
//! the same `Vec<WorkflowyNode>` walks: overdue items sorted by
//! days-overdue, upcoming items in a date window, recent changes by
//! `last_modified`, and a per-todo entry filtered by status and
//! optional query. Pre-2026-05-03 each surface implemented these
//! independently — same logic, two definitions, no enforcement that
//! they stay in sync. The architecture review surfaced this as a
//! latent-divergence risk: the build-time CLI parity test catches the
//! surface (every MCP tool has a CLI subcommand), but it can't catch
//! semantic drift between two parallel implementations.
//!
//! These helpers are the single source of truth. They take `&[WorkflowyNode]`
//! and produce `Vec<serde_json::Value>` for direct embedding in JSON
//! responses — the JSON shape is the contract the MCP responses pin
//! and the CLI mirrors. Keeping the helpers in `utils/` (rather than
//! `server/`) lets the CLI use them without dragging in any of the
//! server's MCP machinery.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{json, Value};

use crate::types::WorkflowyNode;
use crate::utils::date_parser::{is_overdue, parse_due_date_from_node};
use crate::utils::node_paths::{build_node_map, build_node_path_with_map};
use crate::utils::subtree::{is_completed, is_todo};
use crate::utils::tag_parser::parse_node_tags;

/// Build the per-node JSON entry that overdue / upcoming / todos-list
/// responses embed. Centralised so the entry shape (id / name / path /
/// completed flag etc.) doesn't drift between callers.
fn node_entry(
    node: &WorkflowyNode,
    map: &std::collections::HashMap<&str, &WorkflowyNode>,
    extras: Vec<(&str, Value)>,
) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(node.id));
    obj.insert("name".into(), json!(node.name));
    obj.insert("path".into(), json!(build_node_path_with_map(&node.id, map)));
    // Move the extra values in (owned `json!(...)` temporaries the callers
    // build per node) rather than cloning each.
    for (k, v) in extras {
        obj.insert(k.to_string(), v);
    }
    Value::Object(obj)
}

/// Overdue todos, sorted by most-overdue first.
///
/// `nodes`: the full walk result. The function builds its own parent
/// map for path reconstruction. `today`: the comparison date — taking
/// it as a parameter rather than reading the system clock keeps the
/// function pure and lets tests pass arbitrary dates.
/// `include_completed`: when false (the default for `list_overdue`),
/// nodes with `completed_at` set are dropped before the date check.
pub fn compute_overdue(
    nodes: &[WorkflowyNode],
    today: chrono::NaiveDate,
    include_completed: bool,
) -> Vec<Value> {
    let map = build_node_map(nodes);
    let mut hits: Vec<Value> = nodes
        .iter()
        .filter_map(|n| {
            if !include_completed && is_completed(n) {
                return None;
            }
            let due = parse_due_date_from_node(n)?;
            if due >= today {
                return None;
            }
            let days = (today - due).num_days();
            Some(node_entry(
                n,
                &map,
                vec![
                    ("due_date", json!(due.to_string())),
                    ("days_overdue", json!(days)),
                    ("completed", json!(is_completed(n))),
                ],
            ))
        })
        .collect();
    hits.sort_by(|a, b| b["days_overdue"].as_i64().cmp(&a["days_overdue"].as_i64()));
    hits
}

/// Upcoming todos within `[today, today + horizon_days]`, sorted by
/// nearest deadline first. Same purity contract as `compute_overdue`.
///
/// Per-entry field `days_until_due` matches the name the MCP
/// `list_upcoming` and `daily_review` handlers have always emitted —
/// the helper field used to be `days_until`, but the 2026-05-16
/// refactor renamed it so adopting the helper inside the MCP handler
/// is shape-preserving rather than a wire-break.
pub fn compute_upcoming(
    nodes: &[WorkflowyNode],
    today: chrono::NaiveDate,
    horizon_days: i64,
    include_completed: bool,
) -> Vec<Value> {
    let map = build_node_map(nodes);
    let horizon = today + chrono::Duration::days(horizon_days);
    let mut hits: Vec<Value> = nodes
        .iter()
        .filter_map(|n| {
            if !include_completed && is_completed(n) {
                return None;
            }
            let due = parse_due_date_from_node(n)?;
            if due < today || due > horizon {
                return None;
            }
            Some(node_entry(
                n,
                &map,
                vec![
                    ("due_date", json!(due.to_string())),
                    ("days_until_due", json!((due - today).num_days())),
                    ("completed", json!(is_completed(n))),
                ],
            ))
        })
        .collect();
    hits.sort_by(|a, b| a["days_until_due"].as_i64().cmp(&b["days_until_due"].as_i64()));
    hits
}

/// Recently-modified nodes within the last `hours_ago` window, newest
/// first, capped at `limit`. `now_secs` taken as a parameter so tests
/// can pass arbitrary timestamps; production passes
/// `chrono::Utc::now().timestamp()`.
///
/// **UNITS: SECONDS.** The Workflowy API returns `createdAt`,
/// `modifiedAt` and `completedAt` as unix SECONDS (re-measured against
/// production 2026-12-04). Until this release the helper took `now_ms`
/// and built its cutoff in milliseconds, so it compared a ten-digit
/// timestamp against a thirteen-digit floor, every node fell below it, and
/// `get_recent_changes` / `daily_review`'s recent bucket /
/// `get_project_summary`'s `recently_modified` returned nothing for every
/// window, without erroring. The fixtures were milliseconds too, which is
/// how a closed loop that never met the API survived. A caller passing
/// milliseconds here reintroduces exactly that silence.
pub fn compute_recent_changes(
    nodes: &[WorkflowyNode],
    now_secs: i64,
    hours_ago: i64,
    limit: usize,
) -> Vec<Value> {
    let map = build_node_map(nodes);
    let cutoff_secs = now_secs - hours_ago * 60 * 60;
    let mut hits: Vec<Value> = nodes
        .iter()
        .filter_map(|n| {
            let ts = n.last_modified?;
            if ts < cutoff_secs {
                return None;
            }
            Some(node_entry(
                n,
                &map,
                vec![
                    ("modifiedAt", json!(ts)),
                    ("completed", json!(is_completed(n))),
                ],
            ))
        })
        .collect();
    hits.sort_by(|a, b| b["modifiedAt"].as_i64().cmp(&a["modifiedAt"].as_i64()));
    hits.truncate(limit);
    hits
}

/// The `since` answer, shared by the MCP tool and `wflow-do since`.
///
/// `threshold` is the caller's raw value. The public parameter is named in
/// milliseconds (`timestamp_unix_ms`), but the API reports `modifiedAt` in
/// unix SECONDS, and until 2026-12-04 both surfaces compared the two
/// directly: a millisecond threshold sat three orders of magnitude above
/// every real timestamp, so `changed_since` was `false` for every node. The
/// threshold is now normalised through
/// [`crate::utils::date_parser::epoch_to_secs`] (milliseconds or seconds,
/// decided by magnitude) and the payload states both units so a reader
/// never has to guess which one a number is in.
pub fn compute_since(
    node_id: &str,
    name: &str,
    last_modified_secs: Option<i64>,
    threshold: i64,
) -> Value {
    let threshold_secs = crate::utils::date_parser::epoch_to_secs(threshold);
    let changed = last_modified_secs.map(|lm| lm >= threshold_secs).unwrap_or(false);
    json!({
        "node_id": node_id,
        "name": name,
        "last_modified_unix_seconds": last_modified_secs,
        "last_modified_unix_ms": last_modified_secs.map(|lm| lm * 1000),
        "threshold_input": threshold,
        "threshold_unix_seconds": threshold_secs,
        "threshold_unix_ms": threshold_secs * 1000,
        "changed_since": changed,
    })
}

/// The window `created_since` reports on, from the caller's inputs: an
/// explicit start (`since`, unix seconds, or milliseconds detected by
/// magnitude) wins over `days` back from `now_secs` (default 7). `until`,
/// when given, is an exclusive end in the same units. Shared by the MCP tool
/// and `wflow-do created-since` so the two cannot read the same inputs as
/// different windows.
pub fn created_since_window(
    now_secs: i64,
    days: Option<i64>,
    since: Option<i64>,
    until: Option<i64>,
) -> Result<(i64, Option<i64>), String> {
    use crate::utils::date_parser::epoch_to_secs;
    let start = match (since, days) {
        (Some(s), _) => epoch_to_secs(s),
        (None, Some(d)) if d < 0 => return Err(format!("days must not be negative, got {d}")),
        (None, d) => now_secs - d.unwrap_or(7) * crate::defaults::SECONDS_PER_DAY,
    };
    let end = until.map(epoch_to_secs);
    if let Some(e) = end {
        if e <= start {
            return Err(format!(
                "the window is empty: until ({e}) must be after since ({start}), both unix seconds"
            ));
        }
    }
    Ok((start, end))
}

/// One node created inside a `created_since` window.
#[derive(Debug, Clone, Serialize)]
pub struct CreatedEntry {
    pub id: String,
    pub name: String,
    /// Root-to-node display path, as every other list tool gives it.
    pub path: String,
    /// The folders between the reported root and the node, both excluded,
    /// outermost first: the grouping a reader wants ("Link Themes > AI")
    /// without having to strip the root back off `path`, whose segments
    /// are truncated. Under the whole-tree scope, every ancestor.
    pub under_root: Vec<String>,
    /// `createdAt`, unix seconds.
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub completed: bool,
}

/// The arrivals under one requested root.
#[derive(Debug, Clone, Serialize)]
pub struct CreatedSinceRoot {
    /// `None` for the whole-tree scope (no roots requested).
    pub root_id: Option<String>,
    pub root_name: Option<String>,
    pub root_path: Option<String>,
    /// False when the root is not in the tree that was read: absent, or
    /// withheld by the exclusion set. "Could not look" is reported as such,
    /// never as an empty week.
    pub present: bool,
    /// Every node under the root, arrivals or not: the size of the surface
    /// the arrivals are counted against.
    pub descendants: usize,
    /// Nodes under the root created in the window, before `limit`.
    pub added_count: usize,
    /// True when `added` was cut at `limit`.
    pub truncated: bool,
    /// Oldest first, capped at `limit`.
    pub added: Vec<CreatedEntry>,
}

/// What `compute_created_since` reports.
#[derive(Debug, Clone, Serialize)]
pub struct CreatedSince {
    pub since_unix_seconds: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until_unix_seconds: Option<i64>,
    /// Nodes read, after any exclusions.
    pub scanned: usize,
    /// Sum of `added_count` over the roots. A node under two requested
    /// roots counts under each.
    pub count: usize,
    pub roots: Vec<CreatedSinceRoot>,
}

/// Nodes CREATED in `[since_secs, until_secs)`, grouped under `roots`.
///
/// Keyed on `createdAt`, which no other list tool reads:
/// `compute_recent_changes` keys on `modifiedAt`, so a node retitled this
/// week and a node added this week are the same to it, and an answer to
/// "what arrived" built on it reports edits as arrivals.
///
/// Built for a COMPLETE tree (`WorkflowyClient::export_all`). A bounded walk
/// stops quietly at its budget on a large subtree, and an under-read week
/// cannot be told from a quiet one. Each root's membership comes from one
/// descent through a children map, so the cost is linear in the tree per
/// root. An empty `roots` reports the whole input as one block.
pub fn compute_created_since(
    nodes: &[WorkflowyNode],
    roots: &[String],
    since_secs: i64,
    until_secs: Option<i64>,
    limit: usize,
) -> CreatedSince {
    use crate::utils::html::render_display;
    use std::collections::{HashMap, HashSet};

    let map = build_node_map(nodes);
    let mut children: HashMap<&str, Vec<&WorkflowyNode>> = HashMap::new();
    for n in nodes {
        if let Some(p) = n.parent_id.as_deref() {
            children.entry(p).or_default().push(n);
        }
    }
    let in_window = |n: &WorkflowyNode| {
        n.created_at
            .is_some_and(|c| c >= since_secs && until_secs.is_none_or(|u| c < u))
    };
    // Folders between `root` (exclusive; `None` = the top) and `n`
    // (exclusive), outermost first. The seen-set is the cycle guard.
    let under_root = |n: &WorkflowyNode, root: Option<&str>| -> Vec<String> {
        let mut segs = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut cur = n.parent_id.as_deref();
        while let Some(pid) = cur {
            if Some(pid) == root || !seen.insert(pid) {
                break;
            }
            match map.get(pid) {
                Some(parent) => {
                    segs.push(render_display(&parent.name));
                    cur = parent.parent_id.as_deref();
                }
                None => break,
            }
        }
        segs.reverse();
        segs
    };
    let entry = |n: &WorkflowyNode, root: Option<&str>| CreatedEntry {
        id: n.id.clone(),
        name: render_display(&n.name),
        path: build_node_path_with_map(&n.id, &map),
        under_root: under_root(n, root),
        created_at: n.created_at.unwrap_or_default(),
        modified_at: n.last_modified,
        description: n.description.as_deref().map(render_display),
        parent_id: n.parent_id.clone(),
        completed: is_completed(n),
    };
    // Members of one scope, root excluded; `None` = every node.
    let members = |root: Option<&str>| -> Vec<&WorkflowyNode> {
        let Some(root) = root else {
            return nodes.iter().collect();
        };
        let mut out = Vec::new();
        let mut seen: HashSet<&str> = HashSet::from([root]);
        let mut stack: Vec<&str> = vec![root];
        while let Some(id) = stack.pop() {
            for kid in children.get(id).into_iter().flatten() {
                if seen.insert(kid.id.as_str()) {
                    out.push(*kid);
                    stack.push(kid.id.as_str());
                }
            }
        }
        out
    };

    let scopes: Vec<Option<&str>> = if roots.is_empty() {
        vec![None]
    } else {
        roots.iter().map(|r| Some(r.as_str())).collect()
    };
    let mut blocks = Vec::with_capacity(scopes.len());
    let mut count = 0usize;
    for root in scopes {
        let root_node = root.and_then(|r| map.get(r).copied());
        let present = root.is_none() || root_node.is_some();
        let scope_nodes = if present { members(root) } else { Vec::new() };
        let mut added: Vec<&WorkflowyNode> =
            scope_nodes.iter().copied().filter(|n| in_window(n)).collect();
        added.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
        let added_count = added.len();
        count += added_count;
        blocks.push(CreatedSinceRoot {
            root_id: root.map(str::to_string),
            root_name: root_node.map(|n| render_display(&n.name)),
            root_path: root_node.map(|n| build_node_path_with_map(&n.id, &map)),
            present,
            descendants: scope_nodes.len(),
            added_count,
            truncated: added_count > limit,
            added: added.into_iter().take(limit).map(|n| entry(n, root)).collect(),
        });
    }
    CreatedSince {
        since_unix_seconds: since_secs,
        until_unix_seconds: until_secs,
        scanned: nodes.len(),
        count,
        roots: blocks,
    }
}

/// Filter nodes to todos matching the given status (`all` /
/// `pending` / `completed`) and optional substring query (case-
/// insensitive, matched against name + description). Result capped
/// at `limit`. JSON shape includes `completed`, `completed_at`, and
/// `note` (the node's description) alongside the standard entry
/// fields so callers can render the completion state and any
/// attached note. The `note` field was added 2026-05-16 to make
/// helper adoption shape-preserving for the MCP `list_todos`
/// handler — pre-refactor that handler emitted `note` inline; the
/// helper now emits it uniformly so both surfaces stay aligned.
pub fn filter_todos(
    nodes: &[WorkflowyNode],
    status: &str,
    query: Option<&str>,
    limit: usize,
) -> Vec<Value> {
    let map = build_node_map(nodes);
    let q = query.map(|s| s.to_lowercase());
    nodes
        .iter()
        .filter(|n| {
            if !is_todo(n) {
                return false;
            }
            let completed = is_completed(n);
            match status {
                "pending" if completed => return false,
                "completed" if !completed => return false,
                _ => {}
            }
            if let Some(q) = &q {
                let in_name = n.name.to_lowercase().contains(q);
                let in_desc = n
                    .description
                    .as_deref()
                    .map(|d| d.to_lowercase().contains(q))
                    .unwrap_or(false);
                if !in_name && !in_desc {
                    return false;
                }
            }
            true
        })
        .take(limit)
        .map(|n| {
            node_entry(
                n,
                &map,
                vec![
                    ("note", json!(n.description)),
                    ("completed", json!(is_completed(n))),
                    ("completed_at", json!(n.completed_at)),
                ],
            )
        })
        .collect()
}

/// Select the candidate nodes a `bulk_update` will act on, applying the
/// same filter both surfaces inlined before 2026-06-16.
///
/// - `query` (optional): case-insensitive `contains` against the node's
///   name OR description.
/// - `tag` (optional): whole-tag match via `node_has_tag` (so `lead`
///   does not match `#leadership`). The leading `#`/`@` is optional —
///   `node_has_tag` normalises it.
/// - `status`: `"pending"` drops completed nodes, `"completed"` drops
///   pending nodes, anything else (`"all"`) keeps both.
/// - `limit`: caps the returned slice (the caller enforces its own
///   over-limit error separately for the MCP surface).
///
/// Pure — no clock, no client. Both the MCP `bulk_update` handler and
/// the `wflow-do bulk-update` subcommand route through this so the
/// candidate selection cannot drift; the apply step is already shared
/// via `workflows::apply_bulk_op`.
pub fn filter_bulk_candidates<'a>(
    nodes: &'a [WorkflowyNode],
    query: Option<&str>,
    tag: Option<&str>,
    status: &str,
    limit: usize,
) -> Vec<&'a WorkflowyNode> {
    let q = query.map(|s| s.to_lowercase());
    nodes
        .iter()
        .filter(|n| {
            if let Some(q) = &q {
                let in_name = n.name.to_lowercase().contains(q);
                let in_desc = n
                    .description
                    .as_deref()
                    .map(|d| d.to_lowercase().contains(q))
                    .unwrap_or(false);
                if !in_name && !in_desc {
                    return false;
                }
            }
            if let Some(tag) = tag {
                if !crate::utils::tag_parser::node_has_tag(n, tag) {
                    return false;
                }
            }
            let completed = is_completed(n);
            match status {
                "pending" if completed => return false,
                "completed" if !completed => return false,
                _ => {}
            }
            true
        })
        .take(limit)
        .collect()
}

// ---------------------------------------------------------------------
// project_summary
// ---------------------------------------------------------------------

/// Aggregated summary for `get_project_summary`. Single shape both
/// the MCP handler and the `wflow-do project-summary` CLI emit, so
/// the surfaces cannot drift — pre-2026-05-16 the MCP emitted a
/// nested `stats` object with a conditional `tags`/`assignees` pair
/// while the CLI flat-printed counts and stripped tag prefixes, the
/// drift the architecture review on 2026-05-16 surfaced as the
/// most-divergent of the three orchestrations not yet lifted.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummary {
    pub root: ProjectSummaryRoot,
    pub stats: ProjectSummaryStats,
    /// 20-most-recent-first nodes whose `last_modified` is newer than
    /// `now_secs - recent_days * 86_400`. Capped at 20 because the
    /// MCP wire surface has carried that cap since the original
    /// handler and consumers depend on a bounded list.
    pub recently_modified: Vec<Value>,
    /// Tag counts as `#tag → count`. `None` when the caller passed
    /// `include_tags = false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<BTreeMap<String, usize>>,
    /// Assignee counts as `@person → count`. `None` when
    /// `include_tags = false` (the flag governs both — they are the
    /// same parse pass).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignees: Option<BTreeMap<String, usize>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummaryRoot {
    pub id: String,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummaryStats {
    pub total_nodes: usize,
    pub todo_total: usize,
    pub todo_pending: usize,
    pub todo_completed: usize,
    pub completion_percent: usize,
    pub has_due_dates: bool,
    pub overdue_count: usize,
}

/// Compute the project summary over a walked subtree.
///
/// Returns `None` when `root_id` is not present in `nodes` — the
/// caller surfaces this as a `not found` validation failure rather
/// than an empty summary. `today` and `now_secs` are taken as
/// parameters (no system-clock reads) so the function is pure and
/// tests can pass deterministic values.
///
/// `recent_days` is the recently-modified window in days; the
/// resulting list is sorted newest-first and capped at 20.
/// `include_tags` controls whether `tags` / `assignees` are
/// populated — passing `false` skips the per-node tag parse, which
/// matters on big trees.
pub fn compute_project_summary(
    nodes: &[WorkflowyNode],
    root_id: &str,
    today: chrono::NaiveDate,
    now_secs: i64,
    include_tags: bool,
    recent_days: i64,
) -> Option<ProjectSummary> {
    let map = build_node_map(nodes);
    let root = nodes.iter().find(|n| n.id == root_id)?;
    let root_path = build_node_path_with_map(&root.id, &map);

    // SECONDS, not millis: see `compute_recent_changes`.
    let recent_cutoff = now_secs - recent_days * 86_400;

    let mut total = 0usize;
    let mut todo_total = 0usize;
    let mut todo_completed = 0usize;
    let mut overdue_count = 0usize;
    let mut has_due_dates = false;
    let mut tag_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut assignee_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut recent_modified: Vec<(&WorkflowyNode, i64)> = Vec::new();

    for node in nodes {
        total += 1;
        let todo = is_todo(node);
        let completed = is_completed(node);

        if todo {
            todo_total += 1;
            if completed {
                todo_completed += 1;
            }
        }

        if parse_due_date_from_node(node).is_some() {
            has_due_dates = true;
        }
        if is_overdue(node, today) {
            overdue_count += 1;
        }

        if include_tags {
            let parsed = parse_node_tags(node);
            for t in &parsed.tags {
                *tag_counts.entry(format!("#{}", t)).or_default() += 1;
            }
            for a in &parsed.assignees {
                *assignee_counts.entry(format!("@{}", a)).or_default() += 1;
            }
        }

        if let Some(mod_ts) = node.last_modified {
            if mod_ts > recent_cutoff {
                recent_modified.push((node, mod_ts));
            }
        }
    }

    recent_modified.sort_by(|a, b| b.1.cmp(&a.1));
    recent_modified.truncate(20);

    let completion_percent = if todo_total > 0 {
        ((todo_completed as f64 / todo_total as f64) * 100.0).round() as usize
    } else {
        0
    };

    let recently_modified: Vec<Value> = recent_modified
        .iter()
        .map(|(n, ts)| {
            json!({
                "id": n.id,
                "name": n.name,
                "modifiedAt": ts,
                "path": build_node_path_with_map(&n.id, &map),
            })
        })
        .collect();

    Some(ProjectSummary {
        root: ProjectSummaryRoot {
            id: root.id.clone(),
            name: root.name.clone(),
            path: root_path,
        },
        stats: ProjectSummaryStats {
            total_nodes: total,
            todo_total,
            todo_pending: todo_total - todo_completed,
            todo_completed,
            completion_percent,
            has_due_dates,
            overdue_count,
        },
        recently_modified,
        tags: if include_tags { Some(tag_counts) } else { None },
        assignees: if include_tags {
            Some(assignee_counts)
        } else {
            None
        },
    })
}

// ---------------------------------------------------------------------
// daily_review
// ---------------------------------------------------------------------

/// Aggregated four-bucket daily review over a walked subtree. Both
/// the MCP `daily_review` handler and the `wflow-do daily-review`
/// CLI emit this shape, so semantic drift between the surfaces is
/// impossible — pre-2026-05-16 the CLI hardcoded a 7-day horizon
/// and emitted `days_until` while the MCP parameterised
/// `upcoming_days` and emitted `days_until_due`.
///
/// The four buckets reuse the per-bucket aggregation helpers
/// (`compute_overdue`, `compute_upcoming`, `compute_recent_changes`,
/// `filter_todos`) so any future tweak to a bucket's shape lands
/// across all five entry points uniformly.
#[derive(Debug, Clone, Serialize)]
pub struct DailyReview {
    pub as_of: String,
    pub summary: DailyReviewSummary,
    pub overdue: Vec<Value>,
    pub due_soon: Vec<Value>,
    pub recent_changes: Vec<Value>,
    pub top_pending: Vec<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DailyReviewSummary {
    pub total_nodes: usize,
    pub pending_todos: usize,
    pub overdue_count: usize,
    pub due_today: usize,
    pub modified_today: usize,
}

/// Compute the daily review over a walked subtree.
///
/// Bucket parameters:
/// - `upcoming_days`: forward window (days) for `due_soon`.
/// - `recent_days`: backward window (days) for `recent_changes` —
///   converted internally to `recent_days * 24` hours so the
///   helper signature matches `compute_recent_changes`.
/// - `*_limit`: per-bucket caps applied AFTER sorting.
///
/// `today` and `now_secs` (unix SECONDS) are taken as parameters so the function is
/// pure and tests can supply deterministic values.
pub fn compute_daily_review(
    nodes: &[WorkflowyNode],
    today: chrono::NaiveDate,
    now_secs: i64,
    upcoming_days: i64,
    recent_days: i64,
    overdue_limit: usize,
    due_soon_limit: usize,
    recent_limit: usize,
    pending_limit: usize,
) -> DailyReview {
    let mut overdue = compute_overdue(nodes, today, false);
    overdue.truncate(overdue_limit);

    let mut due_soon = compute_upcoming(nodes, today, upcoming_days, false);
    due_soon.truncate(due_soon_limit);

    let mut recent_changes =
        compute_recent_changes(nodes, now_secs, recent_days * 24, recent_limit);
    recent_changes.truncate(recent_limit);

    let top_pending = filter_todos(nodes, "pending", None, pending_limit);

    // Summary stats are computed in one pass over the full node set
    // — the per-bucket helpers already filter+sort+limit, but the
    // summary counts (total nodes, pending count, due-today count,
    // modified-today count) must reflect the whole walk.
    let mut total_nodes = 0usize;
    let mut pending_todos = 0usize;
    let mut due_today = 0usize;
    let mut modified_today = 0usize;
    // SECONDS, not millis: see `compute_recent_changes`.
    let recent_cutoff = now_secs - recent_days * 86_400;

    for node in nodes {
        total_nodes += 1;
        let completed = is_completed(node);
        if is_todo(node) && !completed {
            pending_todos += 1;
        }
        if !completed {
            if let Some(due) = parse_due_date_from_node(node) {
                if due == today {
                    due_today += 1;
                }
            }
        }
        if let Some(ts) = node.last_modified {
            if ts > recent_cutoff {
                modified_today += 1;
            }
        }
    }

    DailyReview {
        as_of: today.to_string(),
        summary: DailyReviewSummary {
            total_nodes,
            pending_todos,
            overdue_count: overdue.len(),
            due_today,
            modified_today,
        },
        overdue,
        due_soon,
        recent_changes,
        top_pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn node(id: &str, name: &str) -> WorkflowyNode {
        WorkflowyNode {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn filter_bulk_candidates_applies_query_tag_status_and_limit() {
        let mut a = node("a", "Buy milk #shop");
        a.description = Some("from the store".into());
        let b = node("b", "Read leadership book #leadership");
        let mut c = node("c", "done task #shop");
        c.completed_at = Some(1_787_995_633);
        let d = node("d", "unrelated note");
        let nodes = vec![a, b, c.clone(), d];

        // Query matches name OR description.
        let q = filter_bulk_candidates(&nodes, Some("store"), None, "all", 100);
        assert_eq!(q.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["a"]);

        // Whole-tag match: `#shop` must NOT be matched by `sho`, and
        // `#lead` must NOT match `#leadership`.
        let shop = filter_bulk_candidates(&nodes, None, Some("shop"), "all", 100);
        assert_eq!(shop.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["a", "c"]);
        let lead = filter_bulk_candidates(&nodes, None, Some("lead"), "all", 100);
        assert!(lead.is_empty(), "`lead` must not match `#leadership`");

        // Status gate via is_completed: pending drops c, completed keeps only c.
        let pending = filter_bulk_candidates(&nodes, None, Some("shop"), "pending", 100);
        assert_eq!(pending.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["a"]);
        let completed = filter_bulk_candidates(&nodes, None, Some("shop"), "completed", 100);
        assert_eq!(completed.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), vec!["c"]);

        // Limit caps the slice.
        let capped = filter_bulk_candidates(&nodes, None, Some("shop"), "all", 1);
        assert_eq!(capped.len(), 1);
    }

    #[test]
    fn compute_overdue_drops_future_dates_and_sorts_most_overdue_first() {
        let mut a = node("a", "due in past");
        a.description = Some("due:2026-05-01".into());
        let mut b = node("b", "due further in past");
        b.description = Some("due:2026-04-25".into());
        let mut c = node("c", "due in future");
        c.description = Some("due:2026-06-01".into());

        let today = NaiveDate::from_ymd_opt(2026, 5, 3).unwrap();
        let hits = compute_overdue(&[a, b, c], today, false);
        assert_eq!(hits.len(), 2, "future-due item must be excluded");
        assert_eq!(
            hits[0]["id"].as_str(),
            Some("b"),
            "most-overdue must come first"
        );
        assert_eq!(
            hits[0]["days_overdue"].as_i64(),
            Some(8),
            "days-overdue computed against `today` parameter"
        );
    }

    #[test]
    fn compute_overdue_excludes_completed_unless_include_completed() {
        let mut a = node("a", "completed and overdue");
        a.description = Some("due:2026-04-25".into());
        a.completed_at = Some(1_787_995_633);

        let today = NaiveDate::from_ymd_opt(2026, 5, 3).unwrap();
        assert!(compute_overdue(&std::slice::from_ref(&a), today, false).is_empty());
        assert_eq!(
            compute_overdue(std::slice::from_ref(&a), today, true).len(),
            1
        );
    }

    #[test]
    fn compute_upcoming_filters_to_window_and_sorts_nearest_first() {
        let mut a = node("a", "due in 5 days");
        a.description = Some("due:2026-05-08".into());
        let mut b = node("b", "due in 2 days");
        b.description = Some("due:2026-05-05".into());
        let mut c = node("c", "due in 30 days (outside 7-day window)");
        c.description = Some("due:2026-06-02".into());

        let today = NaiveDate::from_ymd_opt(2026, 5, 3).unwrap();
        let hits = compute_upcoming(&[a, b, c], today, 7, false);
        assert_eq!(hits.len(), 2, "out-of-window item dropped");
        assert_eq!(hits[0]["id"].as_str(), Some("b"), "nearest-first");
        assert_eq!(
            hits[0]["days_until_due"].as_i64(),
            Some(2),
            "field name `days_until_due` is the wire contract — renamed from `days_until` on 2026-05-16 so the MCP handler can adopt the helper without breaking its existing JSON shape",
        );
    }

    #[test]
    fn compute_recent_changes_respects_window_and_limit() {
        // SECONDS throughout, as the API sends them. These fixtures were
        // milliseconds until 2026-12-04, which made the test agree with the
        // helper and both disagree with the API.
        let mut now = node("now", "modified recently");
        now.last_modified = Some(1_787_990_000);
        let mut old = node("old", "modified long ago");
        old.last_modified = Some(1_700_000_000);
        let mut newer = node("newer", "modified more recently");
        newer.last_modified = Some(1_787_995_633);

        let now_secs = 1_788_000_000;
        let hits = compute_recent_changes(&[now, old, newer], now_secs, 24, 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0]["id"].as_str(), Some("newer"), "newest first");
        let capped = compute_recent_changes(&hits_fixture(), now_secs, 24, 1);
        assert_eq!(capped.len(), 1, "limit caps the list");
    }

    fn hits_fixture() -> Vec<WorkflowyNode> {
        let mut a = node("a", "a");
        a.last_modified = Some(1_787_990_000);
        let mut b = node("b", "b");
        b.last_modified = Some(1_787_995_633);
        vec![a, b]
    }

    /// Regression against the real defect rather than a synthetic one: the
    /// timestamp below is a `modifiedAt` the production API returned
    /// (2026-08-29T10:27Z), read one day later. Under the old millisecond
    /// cutoff a seven-day window excluded it, silently, and a caller could
    /// not tell that answer from a quiet week.
    #[test]
    fn recent_changes_reads_api_timestamps_as_seconds() {
        let mut real = node("real", "a node modified yesterday");
        real.last_modified = Some(1_787_995_633);
        let now_secs = 1_788_077_226; // 2026-08-30T09:07Z
        let hits = compute_recent_changes(std::slice::from_ref(&real), now_secs, 7 * 24, 50);
        assert_eq!(hits.len(), 1, "a node modified yesterday is inside a seven-day window");

        // The old bug, stated so it cannot return quietly: a millisecond
        // floor sits three orders of magnitude above every real timestamp.
        let ms_floor = now_secs * 1_000 - 7 * 24 * 3_600 * 1_000;
        assert!(real.last_modified.unwrap() < ms_floor);
    }

    /// The `since` threshold is named in milliseconds and the API's
    /// `modifiedAt` is in seconds; both forms of the same instant must give
    /// the same answer, and a node modified after it must report changed.
    #[test]
    fn since_compares_in_seconds_whatever_unit_the_threshold_arrives_in() {
        let lm = Some(1_787_995_633); // a real modifiedAt, seconds
        let ms = compute_since("n", "x", lm, 1_787_900_000_000);
        let secs = compute_since("n", "x", lm, 1_787_900_000);
        assert_eq!(ms["changed_since"], json!(true), "ms threshold before the edit");
        assert_eq!(secs["changed_since"], json!(true), "seconds threshold before the edit");
        assert_eq!(ms["threshold_unix_seconds"], secs["threshold_unix_seconds"]);
        let later = compute_since("n", "x", lm, 1_788_000_000_000);
        assert_eq!(later["changed_since"], json!(false), "threshold after the edit");
        assert_eq!(later["last_modified_unix_ms"], json!(1_787_995_633_000i64));
        let unknown = compute_since("n", "x", None, 1_787_900_000);
        assert_eq!(unknown["changed_since"], json!(false));
    }

    #[test]
    fn filter_todos_applies_status_and_query_and_limit() {
        let mut t1 = node("t1", "[ ] write tests");
        t1.layout_mode = Some("todo".into());
        let mut t2 = node("t2", "[x] write more tests");
        t2.layout_mode = Some("todo".into());
        t2.completed_at = Some(1_787_995_633);
        let regular = node("r1", "not a todo");

        let pending = filter_todos(&[t1.clone(), t2.clone(), regular.clone()], "pending", None, 10);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["id"].as_str(), Some("t1"));

        let completed = filter_todos(&[t1.clone(), t2.clone()], "completed", None, 10);
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0]["id"].as_str(), Some("t2"));

        let all = filter_todos(&[t1.clone(), t2.clone()], "all", None, 10);
        assert_eq!(all.len(), 2);

        let by_query = filter_todos(&[t1.clone(), t2.clone()], "all", Some("more"), 10);
        assert_eq!(by_query.len(), 1);
        assert_eq!(by_query[0]["id"].as_str(), Some("t2"));

        let limited = filter_todos(&[t1.clone(), t2.clone()], "all", None, 1);
        assert_eq!(limited.len(), 1);
    }

    #[test]
    fn filter_todos_entry_carries_note_field() {
        // The MCP `list_todos` handler used to emit a `note` field
        // alongside id/name/path/completed/completed_at — pinned
        // here as part of the helper's contract so adoption inside
        // the handler is shape-preserving (no wire break).
        let mut t = node("t", "[ ] do thing");
        t.layout_mode = Some("todo".into());
        t.description = Some("some note body".into());

        let hits = filter_todos(std::slice::from_ref(&t), "all", None, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0]["note"].as_str(),
            Some("some note body"),
            "filter_todos entries must include the description as `note`",
        );
    }

    #[test]
    fn compute_project_summary_counts_todos_overdue_and_tags() {
        let mut t1 = node("t1", "[ ] pending #a @bob");
        t1.layout_mode = Some("todo".into());
        let mut t2 = node("t2", "[x] done #a #b");
        t2.layout_mode = Some("todo".into());
        t2.completed_at = Some(1_787_995_633);
        let mut overdue_node = node("o1", "[ ] overdue");
        overdue_node.layout_mode = Some("todo".into());
        overdue_node.description = Some("due:2026-04-25".into());
        let mut recent_node = node("r1", "modified recently");
        recent_node.last_modified = Some(1_787_995_633); // seconds, as the API sends

        let root = node("root", "Root");
        let nodes = vec![
            root.clone(),
            t1,
            t2,
            overdue_node,
            recent_node,
        ];
        let today = NaiveDate::from_ymd_opt(2026, 5, 16).unwrap();
        let now_secs = 1_788_000_000i64;

        let summary = compute_project_summary(&nodes, "root", today, now_secs, true, 7)
            .expect("root present");

        assert_eq!(summary.stats.total_nodes, 5);
        assert_eq!(summary.stats.todo_total, 3); // t1, t2, overdue_node
        assert_eq!(summary.stats.todo_completed, 1); // t2
        assert_eq!(summary.stats.todo_pending, 2);
        assert_eq!(summary.stats.completion_percent, 33);
        assert!(summary.stats.has_due_dates);
        assert_eq!(summary.stats.overdue_count, 1);
        assert_eq!(summary.root.id, "root");

        let tags = summary.tags.as_ref().expect("include_tags=true");
        assert_eq!(tags.get("#a").copied(), Some(2));
        assert_eq!(tags.get("#b").copied(), Some(1));

        let assignees = summary.assignees.as_ref().expect("include_tags=true");
        assert_eq!(assignees.get("@bob").copied(), Some(1));
    }

    #[test]
    fn compute_project_summary_returns_none_when_root_absent() {
        let other = node("other", "Other");
        let today = NaiveDate::from_ymd_opt(2026, 5, 16).unwrap();
        let summary =
            compute_project_summary(std::slice::from_ref(&other), "missing", today, 0, false, 7);
        assert!(summary.is_none());
    }

    #[test]
    fn compute_project_summary_skips_tag_parse_when_include_tags_false() {
        let mut t = node("t", "[ ] thing #foo");
        t.layout_mode = Some("todo".into());
        let today = NaiveDate::from_ymd_opt(2026, 5, 16).unwrap();
        let summary = compute_project_summary(
            std::slice::from_ref(&t),
            "t",
            today,
            0,
            false,
            7,
        )
        .expect("root present");
        assert!(summary.tags.is_none());
        assert!(summary.assignees.is_none());
    }

    #[test]
    fn compute_daily_review_routes_buckets_through_per_bucket_helpers() {
        let mut overdue_n = node("o1", "[ ] overdue");
        overdue_n.layout_mode = Some("todo".into());
        overdue_n.description = Some("due:2026-04-25".into());
        let mut soon_n = node("s1", "[ ] due soon");
        soon_n.layout_mode = Some("todo".into());
        soon_n.description = Some("due:2026-05-17".into());
        let mut pending_n = node("p1", "[ ] just a pending todo");
        pending_n.layout_mode = Some("todo".into());
        let mut recent_n = node("r1", "modified recently");
        recent_n.last_modified = Some(1_787_995_633); // seconds, as the API sends

        let today = NaiveDate::from_ymd_opt(2026, 5, 16).unwrap();
        let now_secs = 1_788_000_000i64;
        let review = compute_daily_review(
            &[overdue_n, soon_n, pending_n, recent_n],
            today,
            now_secs,
            7,    // upcoming_days
            1,    // recent_days
            10,   // overdue_limit
            20,   // due_soon_limit
            20,   // recent_limit
            20,   // pending_limit
        );

        assert_eq!(review.as_of, "2026-05-16");
        assert_eq!(review.overdue.len(), 1);
        assert_eq!(review.overdue[0]["id"].as_str(), Some("o1"));
        assert_eq!(review.due_soon.len(), 1);
        assert_eq!(review.due_soon[0]["id"].as_str(), Some("s1"));
        assert_eq!(review.recent_changes.len(), 1);
        assert_eq!(review.recent_changes[0]["id"].as_str(), Some("r1"));
        // top_pending includes every pending todo: overdue, due-soon, p1.
        assert_eq!(review.top_pending.len(), 3);
        assert_eq!(review.summary.overdue_count, 1);
        assert_eq!(review.summary.pending_todos, 3);
        assert_eq!(review.summary.modified_today, 1);
    }

    fn created(id: &str, name: &str, parent: Option<&str>, created: i64) -> WorkflowyNode {
        WorkflowyNode {
            id: id.to_string(),
            name: name.to_string(),
            parent_id: parent.map(String::from),
            created_at: Some(created),
            ..Default::default()
        }
    }

    /// A node edited in the window is not a node added in it. Only
    /// `createdAt` decides, the window's end is exclusive, the descendant
    /// count covers the whole surface, and `under_root` excludes both ends.
    #[test]
    fn created_since_counts_additions_not_edits() {
        let mut edited = created("edited", "old link, retitled", Some("folder"), 1_700_500_000);
        edited.last_modified = Some(1_787_900_100);
        let nodes = vec![
            created("root", "Links", None, 1_700_000_000),
            created("folder", "<b>Theme</b> AI", Some("root"), 1_700_000_000),
            created("added", "new link", Some("folder"), 1_787_900_000),
            created("late", "after the window", Some("folder"), 1_788_000_000),
            edited,
        ];
        let out = compute_created_since(&nodes, &["root".into()], 1_787_800_000, Some(1_788_000_000), 50);
        assert_eq!(out.count, 1);
        let block = &out.roots[0];
        assert!(block.present);
        assert_eq!(block.descendants, 4, "folder, added, late, edited");
        assert_eq!(block.added[0].id, "added");
        assert_eq!(block.added[0].under_root, vec!["Theme AI".to_string()], "rendered, root and node excluded");
        assert_eq!(block.root_name.as_deref(), Some("Links"));
    }

    /// "Could not look" is not "nothing was added".
    #[test]
    fn created_since_reports_a_missing_root_as_absent() {
        let nodes = vec![created("a", "elsewhere", None, 1_787_900_000)];
        let out = compute_created_since(&nodes, &["gone".into()], 1_787_800_000, None, 50);
        assert!(!out.roots[0].present);
        assert_eq!(out.roots[0].added_count, 0);
        assert_eq!(out.count, 0);
    }

    /// `limit` caps each root's list, oldest first, while `added_count`
    /// keeps the true total and `truncated` says the list was cut. With no
    /// roots the whole tree is one block.
    #[test]
    fn created_since_caps_per_root_and_reads_the_whole_tree_without_roots() {
        let mut nodes = vec![created("root", "Inbox", None, 1)];
        for i in 0..5 {
            nodes.push(created(&format!("n{i}"), "item", Some("root"), 1_787_900_000 + i));
        }
        let out = compute_created_since(&nodes, &["root".into()], 1_787_800_000, None, 2);
        let block = &out.roots[0];
        assert_eq!((block.added_count, block.added.len(), block.truncated), (5, 2, true));
        assert_eq!(block.added[0].id, "n0");
        let whole = compute_created_since(&nodes, &[], 1_787_800_000, None, 50);
        assert_eq!(whole.roots[0].root_id, None);
        assert_eq!(whole.roots[0].descendants, 6);
        assert_eq!(whole.count, 5);
    }

    #[test]
    fn created_since_window_prefers_since_and_refuses_an_empty_window() {
        let now = 1_788_000_000;
        assert_eq!(created_since_window(now, None, None, None), Ok((now - 7 * 86_400, None)));
        assert_eq!(created_since_window(now, Some(1), None, None), Ok((now - 86_400, None)));
        assert_eq!(
            created_since_window(now, Some(30), Some(1_787_000_000_000), None),
            Ok((1_787_000_000, None)),
            "an explicit start wins, and milliseconds are read as such"
        );
        assert!(created_since_window(now, Some(-1), None, None).is_err());
        assert!(created_since_window(now, None, Some(1_787_000_000), Some(1_787_000_000)).is_err());
    }
}
