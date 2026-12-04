/// Core types for Workflowy data structures
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NodeData {
    #[serde(default, alias = "layoutMode", skip_serializing_if = "Option::is_none")]
    pub layout_mode: Option<String>,
    /// Native-mirror linkage. A mirror node carries `origin_id` (the node it
    /// shows); an origin carries `mirror_ids` (every mirror of it). Read on
    /// PRODUCTION since native mirrors reached it (measured 2026-12-04: a
    /// mirror's `GET /nodes/{id}` and its parent's listing both return the
    /// origin's name and `data.mirror.origin_id`). Distinct from the
    /// convention-based `mirror_of:` / `canonical_of:` note markers that
    /// `create_mirror(native=false)` writes and `audit_mirrors` classifies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror: Option<MirrorLink>,
}

impl NodeData {
    /// True when this node is a native mirror (it names an origin).
    pub fn is_native_mirror(&self) -> bool {
        self.mirror.as_ref().and_then(|m| m.origin_id.as_deref()).is_some()
    }

    /// True when this node is the origin of at least one native mirror.
    pub fn has_native_mirrors(&self) -> bool {
        self.mirror
            .as_ref()
            .and_then(|m| m.mirror_ids.as_ref())
            .is_some_and(|ids| !ids.is_empty())
    }
}

/// Native-mirror linkage carried under a node's `data.mirror`: a mirror
/// node exposes `origin_id`, its origin exposes `mirror_ids`. Both fields
/// are optional and serialise sparse, so a node with neither costs nothing
/// on the wire.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MirrorLink {
    /// Present on a mirror node: the canonical (origin) it reflects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_id: Option<String>,
    /// Present on a canonical node: the ids of every node mirroring it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirror_ids: Option<Vec<String>>,
}

/// Response from the native-mirror-create endpoint
/// (`POST /nodes/{id}/mirror`, production since 2026-12): the new mirror
/// node's id plus the origin it shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateMirrorResponse {
    pub item_id: String,
    pub origin_id: String,
}

/// Sibling placement for a create, a move or a native mirror: the API's
/// `position` field.
///
/// **Why this type exists (measured against production 2026-12-04).**
/// `POST /nodes` and `POST /nodes/{id}/move` honour `position`: three creates
/// carrying `position` 0, 1, 2 read back A, B, C, and `"bottom"` appends;
/// a same-parent move of D with `position: 1` turned A, B, C, D into
/// A, D, B, C. The `priority` field this server used to send is not in the
/// API reference and is DISCARDED: creates carrying `priority` 0, 1, 2 read
/// back C, B, A, identical to sending nothing, because a create with no
/// placement lands at the head. `priority` is therefore never sent on the
/// wire again; the public `priority` parameters survive only as a
/// deprecated alias for an integer position (see [`Position::resolve`]).
///
/// Accepted forms: `"top"`, `"bottom"`, or a non-negative integer (as a JSON
/// number or a numeric string, since some hosts stringify integers). An
/// integer is the 0-based index the node occupies among its siblings after
/// the write. Anything else is refused at the deserialiser, before any
/// write. Native mirrors accept only `top` / `bottom` (API reference); the
/// mirror handler checks [`Position::is_edge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
    Index(u32),
}

impl Position {
    /// Parse the string form: `"top"`, `"bottom"` or a non-negative integer.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "top" => Ok(Position::Top),
            "bottom" => Ok(Position::Bottom),
            _ => raw.parse::<u32>().map(Position::Index).map_err(|_| {
                format!(
                    "invalid position {:?}; expected \"top\", \"bottom\" or a non-negative integer",
                    raw
                )
            }),
        }
    }

    /// Parse a JSON value. `null` and `""` mean "not supplied" (`Ok(None)`),
    /// matching the lenient-integer convention the other optional params use.
    pub fn from_json(v: &serde_json::Value) -> Result<Option<Self>, String> {
        match v {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) if s.is_empty() => Ok(None),
            serde_json::Value::String(s) => Position::parse(s).map(Some),
            serde_json::Value::Number(n) => match n.as_u64() {
                Some(u) if u <= u32::MAX as u64 => Ok(Some(Position::Index(u as u32))),
                _ => Err(format!(
                    "invalid position {}; expected \"top\", \"bottom\" or a non-negative integer",
                    n
                )),
            },
            other => Err(format!(
                "invalid position {}; expected \"top\", \"bottom\" or a non-negative integer",
                other
            )),
        }
    }

    /// The value sent on the wire: a string for the edges, a number for an index.
    pub fn to_wire(self) -> serde_json::Value {
        match self {
            Position::Top => serde_json::json!("top"),
            Position::Bottom => serde_json::json!("bottom"),
            Position::Index(i) => serde_json::json!(i),
        }
    }

    /// `top` or `bottom` — the only forms the native-mirror endpoint accepts.
    pub fn is_edge(self) -> bool {
        matches!(self, Position::Top | Position::Bottom)
    }

    /// Fold the deprecated `priority` alias into a position. `priority` was
    /// never honoured upstream (see the type docs), so the only faithful
    /// reading of a caller's `priority: n` is "put it at index n", which is
    /// what the parameter's description always promised. Supplying both is
    /// refused rather than silently preferring one; a negative priority is
    /// refused because no index is negative.
    pub fn resolve(position: Option<Position>, deprecated_priority: Option<i32>) -> Result<Option<Position>, String> {
        match (position, deprecated_priority) {
            (Some(_), Some(_)) => Err(
                "pass `position` only: `priority` is a deprecated alias for an integer position, and both were supplied"
                    .to_string(),
            ),
            (Some(p), None) => Ok(Some(p)),
            (None, Some(p)) if p < 0 => Err(format!(
                "priority {} is negative; `priority` is a deprecated alias for a non-negative integer position (pass `position` instead)",
                p
            )),
            (None, Some(p)) => Ok(Some(Position::Index(p as u32))),
            (None, None) => Ok(None),
        }
    }
}

impl std::fmt::Display for Position {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Position::Top => f.write_str("top"),
            Position::Bottom => f.write_str("bottom"),
            Position::Index(i) => write!(f, "{}", i),
        }
    }
}

impl Serialize for Position {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        self.to_wire().serialize(ser)
    }
}

impl<'de> Deserialize<'de> for Position {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(de)?;
        match Position::from_json(&v).map_err(serde::de::Error::custom)? {
            Some(p) => Ok(p),
            None => Err(serde::de::Error::custom(
                "position must not be null or empty; expected \"top\", \"bottom\" or a non-negative integer",
            )),
        }
    }
}

/// `deserialize_with` helper for `Option<Position>` fields: `null`, `""` and
/// omission (with `#[serde(default)]`) are `None`; anything else must parse.
pub fn de_opt_position<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<Position>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(de)?;
    match v {
        None => Ok(None),
        Some(v) => Position::from_json(&v).map_err(serde::de::Error::custom),
    }
}

impl schemars::JsonSchema for Position {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("Position")
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [
                { "type": "string", "enum": ["top", "bottom"] },
                { "type": "integer", "minimum": 0 }
            ]
        })
    }
}

/// Newtype wrapper for Workflowy node IDs (UUIDs).
/// Provides type safety to prevent mixing node IDs with arbitrary strings.
///
/// `Deserialize` is a hand-written impl rather than `#[derive]` so the
/// host-encoded literal strings `"null"` / `"undefined"` reject up-front
/// at the parameter boundary instead of routing as opaque IDs that the
/// API layer fails on later. Surfaced 2026-05-09 by a Claude Desktop
/// session that observed `parent_id="null"` (string, not JSON `null`)
/// landing at contextually-derived destinations across three calls in a
/// row — the symptom of a host serialiser that emits `"null"` for what
/// should have been an explicit UUID. The wire-level fix is to refuse
/// the literal at the deserialiser, with a path-aware message naming
/// the field, so the model self-corrects on retry.
///
/// Empty string is preserved (some handlers special-case `""` as the
/// workspace-root sentinel — see `list_children`'s `None | Some("")`
/// pattern). Whitespace-only is rejected because no real UUID is
/// whitespace, and silent acceptance hides quoting bugs.
///
/// Pinned by the regression tests `null_required_uuid_field_error_names_the_field`
/// (JSON-null) and `literal_null_string_in_required_uuid_field_error_names_the_field`
/// (string-"null") plus the `tests::node_id_*` family below.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Hash, Default)]
#[serde(transparent)]
pub struct NodeId(pub String);

impl<'de> Deserialize<'de> for NodeId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        let trimmed = s.trim();
        // Reject host-encoded JS literals that surfaced as silently
        // routed UUIDs in the 2026-05-09 incident. The skill's UUID
        // Parameter Discipline tells the assistant never to emit the
        // literal four-char string "null"; the server now enforces it.
        if trimmed.eq_ignore_ascii_case("null") || trimmed.eq_ignore_ascii_case("undefined") {
            return Err(serde::de::Error::custom(format!(
                "literal \"{}\" is not a valid UUID; supply an explicit UUID or omit the field",
                trimmed
            )));
        }
        // Reject whitespace-only payloads. An empty string ("") is left
        // alone because some handlers (e.g. list_children) treat it as
        // the workspace-root sentinel. Whitespace, by contrast, is never
        // a real UUID and silently accepting it hides host-side quoting
        // bugs that should be caught at the deserialiser.
        if !s.is_empty() && trimmed.is_empty() {
            return Err(serde::de::Error::custom(
                "whitespace-only string is not a valid UUID; pass an explicit UUID, an empty string for workspace root, or omit the field",
            ));
        }
        Ok(NodeId(s))
    }
}

impl NodeId {
    /// Create a NodeId from a string without validation (for internal/trusted use).
    pub fn new_unchecked(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Get the inner string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for NodeId {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for NodeId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for NodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for NodeId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for NodeId {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl PartialEq<NodeId> for String {
    fn eq(&self, other: &NodeId) -> bool {
        self.as_str() == other.0.as_str()
    }
}

impl PartialEq<String> for NodeId {
    fn eq(&self, other: &String) -> bool {
        self.0.as_str() == other.as_str()
    }
}

impl PartialEq<&str> for NodeId {
    fn eq(&self, other: &&str) -> bool {
        self.0.as_str() == *other
    }
}

impl schemars::JsonSchema for NodeId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("NodeId")
    }

    fn json_schema(gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        // Render as a plain string in JSON Schema so MCP clients see a string field
        String::json_schema(gen)
    }
}

/// Serialize a node-text string as its clean display form (HTML markup the
/// API added on write is rendered back to text). See [`WorkflowyNode::name`].
fn serialize_rendered_str<S: serde::Serializer>(s: &str, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(&crate::utils::html::render_display(s))
}

/// `Option` companion to [`serialize_rendered_str`]. Only invoked for `Some`
/// (the field carries `skip_serializing_if = "Option::is_none"`); the `None`
/// arm is defensive.
fn serialize_rendered_opt_str<S: serde::Serializer>(
    v: &Option<String>,
    ser: S,
) -> Result<S::Ok, S::Error> {
    match v {
        Some(s) => ser.serialize_str(&crate::utils::html::render_display(s)),
        None => ser.serialize_none(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkflowyNode {
    #[serde(default)]
    pub id: String,
    // Rendered to clean display text on serialisation (2026.01 reconciliation):
    // since the API parses markdown on write, stored names carry <b>/<a>/<time>
    // markup. The wire form is the human-readable text; internal Rust logic
    // (cache, name-index ingest, mirror/name comparisons) reads the raw `.name`
    // field, which is untouched — serialisation is output-only (nodes are held
    // in the cache as structs and never JSON-round-tripped internally).
    #[serde(default, serialize_with = "serialize_rendered_str")]
    pub name: String,
    // Absent-`None` fields and the empty `children` list are skipped on
    // serialisation (2026-07-21): a 10 000-node `get_subtree` used to emit
    // `"color": null, "tags": null, …` for every node — the bulk of a large
    // walk payload was literal nulls, paid for in tokens and transport on
    // every big read. Absent-vs-null is semantically identical to every
    // known consumer, and the read path is unaffected (`Option` + `default`
    // deserialise absent fields fine).
    /// Maps from API field "note"
    #[serde(
        alias = "note",
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_rendered_opt_str"
    )]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Maps from API field "modifiedAt"
    #[serde(alias = "modifiedAt", skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified_user_id: Option<String>,
    /// Maps from API field "completedAt"
    #[serde(alias = "completedAt", skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<String>,
    #[serde(default)]
    pub shared: bool,
    /// Maps from API field "completed"
    #[serde(default)]
    pub completed: bool,
    /// Maps from API field "createdAt"
    #[serde(default, alias = "createdAt", skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    /// Nested data object from API (contains layoutMode etc.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<NodeData>,
    /// Maps from API field "priority"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i64>,
}

impl WorkflowyNode {
    /// True when this node is a native mirror: its name and note are its
    /// origin's, read through it.
    pub fn is_native_mirror(&self) -> bool {
        self.data.as_ref().is_some_and(NodeData::is_native_mirror)
    }

    /// True when this node is the origin of at least one native mirror.
    pub fn has_native_mirrors(&self) -> bool {
        self.data.as_ref().is_some_and(NodeData::has_native_mirrors)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeWithPath {
    pub node: WorkflowyNode,
    pub path: Vec<String>,
    pub level: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelatedNode {
    pub id: String,
    pub name: String,
    pub relevance: f64,
}

/// One entry of `GET /targets`: a key the API accepts in place of a node
/// id, its type (`system` for inbox/today/…, `shortcut` for a user-defined
/// key), and the display name of the node it resolves to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowyTarget {
    pub key: String,
    #[serde(rename = "type")]
    pub target_type: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedNode {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisContentNode {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisContentResult {
    pub nodes: Vec<AnalysisContentNode>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowyApiResponse {
    pub nodes: Option<Vec<WorkflowyNode>>,
    pub id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOperationResult {
    pub nodes: Vec<CreatedNode>,
    pub errors: Vec<String>,
}

/// Types for request/response handling
#[derive(Debug, Clone)]
pub struct TaskMapResult {
    pub html: String,
    pub task_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeType {
    Subtree,
    Children,
    Self_,
}

impl std::str::FromStr for ScopeType {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "subtree" => Ok(ScopeType::Subtree),
            "children" => Ok(ScopeType::Children),
            "self" => Ok(ScopeType::Self_),
            _ => Err(format!("Invalid scope: {}", s)),
        }
    }
}

/// Cache entry wrapper
#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub node: WorkflowyNode,
    pub timestamp: std::time::SystemTime,
}

/// Parent-to-children mapping for O(n) cache invalidation
pub type ChildrenIndex = HashMap<String, Vec<String>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_accepts_edges_and_non_negative_integers_only() {
        assert_eq!(Position::parse("top"), Ok(Position::Top));
        assert_eq!(Position::parse("bottom"), Ok(Position::Bottom));
        assert_eq!(Position::parse("3"), Ok(Position::Index(3)));
        for bad in ["Top", "first", "-1", "1.5", " top"] {
            assert!(Position::parse(bad).is_err(), "{bad} must be refused");
        }
        let v: Position = serde_json::from_str("2").unwrap();
        assert_eq!(v, Position::Index(2));
        let v: Position = serde_json::from_str(r#""7""#).unwrap();
        assert_eq!(v, Position::Index(7), "stringified integers are accepted");
        assert!(serde_json::from_str::<Position>("-1").is_err());
        assert!(serde_json::from_str::<Position>("true").is_err());
        assert!(serde_json::from_str::<Position>("null").is_err());
        assert_eq!(Position::Index(4).to_wire(), serde_json::json!(4));
        assert_eq!(Position::Bottom.to_wire(), serde_json::json!("bottom"));
        assert!(Position::Top.is_edge() && !Position::Index(0).is_edge());
    }

    #[test]
    fn deprecated_priority_maps_to_an_integer_position() {
        assert_eq!(Position::resolve(None, Some(3)), Ok(Some(Position::Index(3))));
        assert_eq!(Position::resolve(Some(Position::Top), None), Ok(Some(Position::Top)));
        assert_eq!(Position::resolve(None, None), Ok(None));
        assert!(Position::resolve(None, Some(-1)).is_err(), "no index is negative");
        assert!(
            Position::resolve(Some(Position::Bottom), Some(0)).is_err(),
            "both supplied is refused rather than silently preferring one"
        );
    }
    use serde_json::json;

    // --- NodeId tests ---

    #[test]
    fn test_node_id_from_string() {
        let id = NodeId::from("abc-123".to_string());
        assert_eq!(id.as_str(), "abc-123");
    }

    #[test]
    fn test_node_id_from_str() {
        let id = NodeId::from("abc-123");
        assert_eq!(id.as_str(), "abc-123");
    }

    #[test]
    fn test_node_id_deref() {
        let id = NodeId::from("abc-123");
        // Should be usable wherever &str is expected
        assert!(id.contains("abc"));
        assert_eq!(&*id, "abc-123");
    }

    #[test]
    fn test_node_id_display() {
        let id = NodeId::from("abc-123");
        assert_eq!(format!("{}", id), "abc-123");
    }

    #[test]
    fn test_node_id_partial_eq_string() {
        let id = NodeId::from("abc-123");
        let s = "abc-123".to_string();
        assert_eq!(id, s);
        assert_eq!(s, id);
    }

    #[test]
    fn test_node_id_partial_eq_str() {
        let id = NodeId::from("abc-123");
        assert_eq!(id, "abc-123");
    }

    #[test]
    fn test_node_id_serde_transparent() {
        // Serialize: NodeId should produce a plain JSON string
        let id = NodeId::from("abc-123");
        let json = serde_json::to_value(&id).unwrap();
        assert_eq!(json, json!("abc-123"));

        // Deserialize: plain JSON string should produce NodeId
        let id2: NodeId = serde_json::from_value(json!("def-456")).unwrap();
        assert_eq!(id2.as_str(), "def-456");
    }

    #[test]
    fn test_node_id_default() {
        let id = NodeId::default();
        assert_eq!(id.as_str(), "");
    }

    /// Pinning the 2026-05-09 fix: literal `"null"` (JS string, not JSON null)
    /// is rejected at the deserialiser. Surfaced when a Claude Desktop
    /// session emitted `parent_id="null"` for `create_node` and `create_mirror`
    /// across three calls; the server silently routed those to contextual
    /// destinations rather than failing loudly. Refusing the literal here
    /// means the failure is observable at the wire and the host can
    /// self-correct on retry. Case-insensitive because hosts also emit
    /// `"NULL"` and `"Null"`; whitespace-trimmed for the same reason.
    #[test]
    fn test_node_id_rejects_literal_null_string() {
        for variant in ["null", "NULL", "Null", "  null  "] {
            let result: serde_json::Result<NodeId> =
                serde_json::from_value(json!(variant));
            let err = result.expect_err(&format!(
                "variant {:?} must reject — literal `null` is not a UUID",
                variant
            ));
            let msg = err.to_string();
            assert!(
                msg.contains("not a valid UUID"),
                "error must explain the constraint, got: {}",
                msg
            );
        }
    }

    /// Symmetric pin: literal `"undefined"` (JS host emits this when a
    /// reactive UUID binding is unresolved) is rejected the same way.
    #[test]
    fn test_node_id_rejects_literal_undefined_string() {
        let result: serde_json::Result<NodeId> = serde_json::from_value(json!("undefined"));
        let err = result.expect_err("literal `undefined` must reject");
        assert!(err.to_string().contains("not a valid UUID"));
    }

    /// Empty string is preserved — handlers like `list_children` use
    /// it as the workspace-root sentinel via `None | Some("")`. The
    /// deserialiser must NOT reject empty; the rejection lives at the
    /// handler when the operation requires a real ID.
    #[test]
    fn test_node_id_accepts_empty_string() {
        let id: NodeId = serde_json::from_value(json!("")).expect("empty string must deserialize");
        assert_eq!(id.as_str(), "");
    }

    /// Whitespace-only input is rejected. No real UUID is whitespace,
    /// and silent acceptance hides host-side quoting bugs.
    #[test]
    fn test_node_id_rejects_whitespace_only() {
        for variant in ["   ", "\t", "\n"] {
            let result: serde_json::Result<NodeId> =
                serde_json::from_value(json!(variant));
            assert!(
                result.is_err(),
                "whitespace-only {:?} must reject",
                variant
            );
        }
    }

    // --- WorkflowyNode API deserialization tests ---

    #[test]
    fn test_workflowy_node_deserialize_api_format() {
        // Simulates the actual Workflowy API response format
        let api_json = json!({
            "id": "c1ef1ad5-ce38-8fed-bf6f-4737f286b86a",
            "name": "Tasks",
            "note": "Some description",
            "parent_id": null,
            "priority": 5900,
            "completed": false,
            "data": { "layoutMode": "h2" },
            "createdAt": 1765373200,
            "modifiedAt": 1772305834,
            "completedAt": null
        });

        let node: WorkflowyNode = serde_json::from_value(api_json).unwrap();
        assert_eq!(node.id, "c1ef1ad5-ce38-8fed-bf6f-4737f286b86a");
        assert_eq!(node.name, "Tasks");
        // "note" maps to "description" via serde alias
        assert_eq!(node.description.as_deref(), Some("Some description"));
        assert_eq!(node.parent_id, None);
        // "modifiedAt" maps to "last_modified" via serde alias
        assert_eq!(node.last_modified, Some(1772305834));
        // "createdAt" maps to "created_at" via serde alias
        assert_eq!(node.created_at, Some(1765373200));
        assert!(!node.completed);
        assert_eq!(node.priority, Some(5900));
        // Nested data
        let data = node.data.unwrap();
        assert_eq!(data.layout_mode.as_deref(), Some("h2"));
    }

    #[test]
    fn test_workflowy_node_deserialize_minimal() {
        // Minimal response — only required fields
        let api_json = json!({
            "id": "abc",
            "name": "Test"
        });

        let node: WorkflowyNode = serde_json::from_value(api_json).unwrap();
        assert_eq!(node.id, "abc");
        assert_eq!(node.name, "Test");
        assert_eq!(node.description, None);
        assert_eq!(node.last_modified, None);
        assert!(!node.completed);
    }

    #[test]
    fn test_workflowy_node_completed_at_alias() {
        let api_json = json!({
            "id": "abc",
            "name": "Done",
            "completed": true,
            "completedAt": 1700000000
        });

        let node: WorkflowyNode = serde_json::from_value(api_json).unwrap();
        assert!(node.completed);
        assert_eq!(node.completed_at, Some(1700000000));
    }

    /// Serialised nodes omit absent optionals and the empty children list
    /// (2026-07-21): on a 10k-node walk the nulls were the bulk of the
    /// payload. Present values must still serialise, and a trimmed
    /// payload must round-trip losslessly.
    #[test]
    fn serialised_node_omits_none_fields_and_empty_children() {
        let sparse = WorkflowyNode {
            id: "n1".to_string(),
            name: "Sparse".to_string(),
            ..Default::default()
        };
        let v = serde_json::to_value(&sparse).unwrap();
        let obj = v.as_object().unwrap();
        for absent in [
            "description", "parent_id", "last_modified", "last_modified_user_id",
            "completed_at", "layout_mode", "color", "tags", "assignee",
            "children", "created_at", "data", "priority",
        ] {
            assert!(!obj.contains_key(absent), "{} must be omitted when absent", absent);
        }
        assert_eq!(obj["id"], "n1");

        let full = WorkflowyNode {
            id: "n2".to_string(),
            name: "Full".to_string(),
            description: Some("note".to_string()),
            parent_id: Some("p".to_string()),
            priority: Some(3),
            children: vec!["c1".to_string()],
            ..Default::default()
        };
        let v = serde_json::to_value(&full).unwrap();
        assert_eq!(v["description"], "note");
        assert_eq!(v["parent_id"], "p");
        assert_eq!(v["priority"], 3);
        assert_eq!(v["children"][0], "c1");

        let back: WorkflowyNode = serde_json::from_value(serde_json::to_value(&sparse).unwrap()).unwrap();
        assert_eq!(back.id, sparse.id);
        assert_eq!(back.description, None);
        assert!(back.children.is_empty());
    }
}

/// What a *verified* completion write observed on read-back. Returned by
/// `WorkflowyClient::set_completion_verified` so a caller can report the
/// server-derived `completedAt` rather than a bare success string — the
/// string was the whole defect on 2026-09-14.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompletionOutcome {
    pub node_id: String,
    pub completed: bool,
    pub completed_at: Option<i64>,
}
