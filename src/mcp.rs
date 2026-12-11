//! Serve verified graphs with optional operator-allowlisted local ingestion.
#[path = "mcp_investigation.rs"]
mod investigation;
use anyhow::{Context, Result, ensure};
use investigation::{Analysis, CaptureRequest, LocalQuery, PayloadQuery, Retained, Workers};
use rmcp::{
    ServerHandler, ServiceExt, handler::server::wrapper::Parameters, tool, tool_handler,
    tool_router,
};
use schemars::JsonSchema;

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(clap::Args)]
pub struct Options {
    /// JSON list of repository, reference, file (relative to catalog) and sha256.
    #[arg(long)]
    catalog: Option<PathBuf>,
    /// Allow local ingestion under an operator-selected NAME=PATH alias. Repeatable.
    #[arg(long, value_parser = local_repository)]
    allow_repository: Vec<LocalRepository>,
    #[command(flatten)]
    workers: Workers,
}
#[derive(Clone)]
struct LocalRepository {
    name: String,
    path: PathBuf,
}

fn local_repository(value: &str) -> Result<LocalRepository, String> {
    let (name, path) = value.split_once('=').ok_or("expected NAME=PATH")?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        return Err(
            "repository alias must contain only letters, digits, underscores or hyphens".into(),
        );
    }
    let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
    let repo = git2::Repository::open(&path).map_err(|e| e.to_string())?;
    let root = repo
        .workdir()
        .unwrap_or(repo.path())
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if root != path {
        return Err("repository path must be its worktree or bare repository root".into());
    }
    Ok(LocalRepository {
        name: name.into(),
        path,
    })
}

#[derive(Deserialize)]
struct SourceFile {
    title: String,
    kind: String,
    file: PathBuf,
    sha256: String,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    sources: Vec<SourceFile>,
    repository: String,
    reference: String,
    file: PathBuf,
    sha256: String,
}
struct Publication {
    meta: Value,
    nodes: Vec<Value>,
    edges: Vec<Value>,
    events: Vec<Value>,
    evidence: Vec<Value>,
    sources: Vec<Value>,
}
type Catalog = Arc<RwLock<BTreeMap<String, Arc<Publication>>>>;

fn read_rows(
    db: &Connection,
    sql: &str,
    mut convert: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<Value>,
) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(sql)?;
    Ok(stmt
        .query_map([], |r| convert(r))?
        .collect::<rusqlite::Result<_>>()?)
}
fn publish(base: &Path, e: Entry) -> Result<(String, Publication)> {
    ensure!(e.sources.len() <= 32, "too many published sources");
    let mut sources = Vec::new();
    for source in &e.sources {
        let path = base.join(&source.file);
        ensure!(
            fs::metadata(&path)?.len() <= 1 << 20,
            "published source exceeds 1 MiB"
        );
        let text = fs::read_to_string(path)?;
        ensure!(
            hex::encode(Sha256::digest(text.as_bytes())) == source.sha256,
            "source digest mismatch for {}",
            source.title
        );
        sources.push(
            json!({"title":source.title,"kind":source.kind,"sha256":source.sha256,"text":text}),
        );
    }
    let path = base.join(e.file);
    ensure!(
        fs::metadata(&path)?.len() <= 128 << 20,
        "published graph exceeds 128 MiB"
    );
    let bytes = fs::read(&path)?;
    ensure!(
        hex::encode(Sha256::digest(&bytes)) == e.sha256,
        "digest mismatch for {}",
        e.repository
    );
    // Query the exact bytes that passed the digest check, even if the catalog file is replaced.
    let mut verified = tempfile::NamedTempFile::new()?;
    verified.write_all(&bytes)?;
    let db = Connection::open_with_flags(verified.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let app: i64 = db.query_row("PRAGMA application_id", [], |r| r.get(0))?;
    ensure!(version == 1 && app == 1263094863, "unsupported graph");
    let nodes = read_rows(&db, "SELECT id,kind,key FROM node ORDER BY id", |r| {
        Ok(json!([
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?
        ]))
    })?;
    let events = read_rows(
        &db,
        "SELECT ordinal,commit_node,committer_unix FROM event ORDER BY committer_unix,ordinal",
        |r| {
            Ok(json!([
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?
            ]))
        },
    )?;
    let edges = read_rows(
        &db,
        "SELECT src,rel,dst,event FROM edge ORDER BY event,src,rel,dst",
        |r| {
            Ok(json!([
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?
            ]))
        },
    )?;
    let (snapshot, tip): (String, String) =
        db.query_row("SELECT snapshot,tip FROM source", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    // Events in the SQL projection retain their ordinal in the compressed source timeline.
    let compressed: Vec<u8> = db.query_row("SELECT timeline_zlib FROM source", [], |r| r.get(0))?;
    const MAX_TIMELINE: u64 = 128 << 20;
    let mut decoded = Vec::new();
    flate2::read::ZlibDecoder::new(&compressed[..])
        .take(MAX_TIMELINE + 1)
        .read_to_end(&mut decoded)?;
    ensure!(
        decoded.len() as u64 <= MAX_TIMELINE,
        "oversized retained timeline"
    );
    let timeline: Value = serde_json::from_slice(&decoded)?;
    let records = timeline["events"]
        .as_array()
        .context("missing source events")?;
    ensure!(records.len() == events.len(), "source event count mismatch");
    let mut density = [0_u64; 32];
    if let (Some(first), Some(last)) = (events.first(), events.last()) {
        let start = first[2].as_i64().context("missing start")?;
        let span = (last[2].as_i64().context("missing end")? as i128 - start as i128).max(1);
        for event in &events {
            let delta = event[2].as_i64().context("missing event time")? as i128 - start as i128;
            density[((delta * 32 / span) as usize).min(31)] += 1;
        }
    }
    let meta = json!({"sources":sources.len(),"density":density,"id":e.sha256,"repository":e.repository,"reference":e.reference,"snapshot":snapshot,"tip":tip,"events":events.len(),"edges":edges.len(),"nodes":nodes.len(),"start":events.first().map(|v|&v[2]),"end":events.last().map(|v|&v[2])});
    Ok((
        e.sha256,
        Publication {
            meta,
            nodes,
            edges,
            events,
            evidence: records.clone(),
            sources,
        },
    ))
}

pub fn serve(opts: Options) -> Result<()> {
    let catalog_path = opts
        .catalog
        .or_else(|| {
            std::env::var_os("KAONA_CATALOG")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            std::env::var_os("KAONA_BUNDLED_CATALOG")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from("examples/catalog.json"));
    let entries: Vec<Entry> =
        serde_json::from_slice(&fs::read(&catalog_path).context("open graph catalog")?)?;
    let mut catalog = BTreeMap::new();
    for entry in entries {
        let (id, p) = publish(catalog_path.parent().unwrap_or(Path::new(".")), entry)?;
        ensure!(
            catalog.insert(id, Arc::new(p)).is_none(),
            "duplicate graph in catalog"
        );
    }
    let mut repositories = BTreeMap::new();
    for local in opts.allow_repository {
        ensure!(
            repositories.insert(local.name, local.path).is_none(),
            "duplicate repository alias"
        );
    }
    let mut workers = opts.workers;
    workers.validate(&repositories)?;
    let server = EvidenceServer {
        catalog: Arc::new(RwLock::new(catalog)),
        repositories: Arc::new(repositories),
        ingest_active: Arc::new(AtomicBool::new(false)),
        retained: Arc::new(RwLock::new(BTreeMap::new())),
        workers: Arc::new(workers),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let service = server.serve(rmcp::transport::stdio()).await?;
            service.waiting().await?;
            Ok(())
        })
}

#[derive(Clone)]
struct EvidenceServer {
    catalog: Catalog,
    repositories: Arc<BTreeMap<String, PathBuf>>,
    ingest_active: Arc<AtomicBool>,
    retained: Arc<RwLock<BTreeMap<String, Arc<Retained>>>>,
    workers: Arc<Workers>,
}

// Owned by the blocking worker, not the cancellable request future.
struct IngestSlot(Arc<AtomicBool>);
impl Drop for IngestSlot {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Collection {
    Nodes,
    Edges,
    Events,
    Sources,
}

#[derive(Deserialize, JsonSchema)]
struct Page {
    /// Graph SHA-256 returned by list_repositories.
    graph: String,
    collection: Collection,
    #[serde(default)]
    offset: usize,
    /// Rows to return, from 1 to 100. Defaults to 50.
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct Event {
    graph: String,
    /// Source ordinal from an events row.
    ordinal: usize,
}

#[derive(Deserialize, JsonSchema)]
struct Source {
    graph: String,
    /// Source SHA-256 from the sources collection.
    sha256: String,
}

impl EvidenceServer {
    fn publication(&self, id: &str) -> Result<Arc<Publication>, String> {
        self.catalog
            .read()
            .map_err(|_| "catalog unavailable")?
            .get(id)
            .cloned()
            .ok_or_else(|| "Unknown published graph".into())
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Ingest {
    /// Operator-configured repository alias, never a filesystem path or URL.
    repository: String,
    /// Locally available Git revision. Defaults to HEAD.
    revision: Option<String>,
}

impl EvidenceServer {
    async fn ingest(&self, q: Ingest, cancelled: impl Fn() -> bool) -> Result<String, String> {
        self.capture_local(
            CaptureRequest {
                repository: q.repository,
                revision: q.revision,
                all_refs: false,
            },
            cancelled,
        )
        .await
    }
}

#[tool_router]
impl EvidenceServer {
    /// Discover operator-allowlisted local aliases and enabled integrations. Never exposes host paths.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn list_local_repositories(&self) -> String {
        self.local_repositories()
    }

    /// List locally available Git refs with byte-preserving names, object IDs and pagination; no fetch.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    async fn list_local_refs(
        &self,
        Parameters(q): Parameters<LocalQuery>,
    ) -> Result<String, String> {
        self.refs(q).await
    }

    /// Capture a revision or all local refs into a retained session snapshot. Publish attribution when a captured commit root exists; otherwise return explicit graph_published=false. At most eight snapshots per session; cleaned on graceful shutdown.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = false
    ))]
    async fn capture_repository(
        &self,
        Parameters(q): Parameters<CaptureRequest>,
        ctx: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<String, String> {
        self.capture_local(q, || ctx.ct.is_cancelled()).await
    }

    /// Run an existing Kaona analysis against a session-owned snapshot. Index before history; developer_timeline before graph_pack or github_enrich. Paths are literal repository-relative names, never host paths. Inspect commits to discover authorized blob payloads. External workers and GitHub require explicit operator configuration. Cancellation discards local derived state, not external requests already sent. Responses above 4 MiB fail atomically.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = true
    ))]
    async fn analyze_snapshot(
        &self,
        Parameters(q): Parameters<Analysis>,
        ctx: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<String, String> {
        self.analyze(q, || ctx.ct.is_cancelled()).await
    }

    /// Read an authorized captured blob or generated analysis report, at most 128 KiB, as exact hex bytes. Build and arbitrary store members are never exposed.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    async fn read_captured_payload(
        &self,
        Parameters(q): Parameters<PayloadQuery>,
    ) -> Result<String, String> {
        self.payload(q).await
    }

    /// Capture a locally available revision from an operator-allowlisted repository and expose its attribution graph for this session. Disabled unless configured by the operator; no fetch or credentials.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = false
    ))]
    async fn ingest_repository(
        &self,
        Parameters(q): Parameters<Ingest>,
        ctx: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<String, String> {
        self.ingest(q, || ctx.ct.is_cancelled()).await
    }

    /// List published repositories with their graph IDs, snapshot IDs, reference and coverage counts.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn list_repositories(&self) -> String {
        json!(
            self.catalog
                .read()
                .expect("catalog lock poisoned")
                .values()
                .map(|p| &p.meta)
                .collect::<Vec<_>>()
        )
        .to_string()
    }

    /// Read graph rows. Nodes are [id, kind, key], edges [source, relation, target, event ordinal], events [ordinal, commit node, UTC seconds]. Sources list document metadata.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn read_graph(&self, Parameters(q): Parameters<Page>) -> Result<String, String> {
        let p = self.publication(&q.graph)?;
        let limit = q.limit.unwrap_or(50);
        if !(1..=100).contains(&limit) {
            return Err("limit must be between 1 and 100".into());
        }
        let rows = match q.collection {
            Collection::Nodes => &p.nodes,
            Collection::Edges => &p.edges,
            Collection::Events => &p.events,
            Collection::Sources => &p.sources,
        };
        let end = q.offset.saturating_add(limit).min(rows.len());
        let page = rows
            .get(q.offset..end)
            .ok_or("offset exceeds collection size")?;
        let items = if matches!(q.collection, Collection::Sources) {
            page.iter()
                .map(|s| json!({"title":s["title"],"kind":s["kind"],"sha256":s["sha256"]}))
                .collect()
        } else {
            page.to_vec()
        };
        Ok(
            json!({"items":items,"total":rows.len(),"next_offset":(end<rows.len()).then_some(end)})
                .to_string(),
        )
    }

    /// Read the retained event record cited by a graph ordinal.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn read_event(&self, Parameters(q): Parameters<Event>) -> Result<String, String> {
        self.publication(&q.graph)?
            .evidence
            .get(q.ordinal)
            .map(Value::to_string)
            .ok_or_else(|| "Unknown event ordinal".into())
    }

    /// Retrieve a verified study document, including kind, digest and original UTF-8 text.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn read_source(&self, Parameters(q): Parameters<Source>) -> Result<String, String> {
        self.publication(&q.graph)?
            .sources
            .iter()
            .find(|s| s["sha256"].as_str() == Some(&q.sha256))
            .map(Value::to_string)
            .ok_or_else(|| "Unknown study source".into())
    }
}

#[tool_handler]
impl ServerHandler for EvidenceServer {}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(repositories: BTreeMap<String, PathBuf>) -> EvidenceServer {
        EvidenceServer {
            catalog: Arc::new(RwLock::new(BTreeMap::new())),
            repositories: Arc::new(repositories),
            ingest_active: Arc::new(AtomicBool::new(false)),
            retained: Arc::new(RwLock::new(BTreeMap::new())),
            workers: Arc::new(Workers::default()),
        }
    }

    fn ingest(
        server: &EvidenceServer,
        repository: &str,
        revision: Option<&str>,
    ) -> Result<String, String> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(server.ingest(
                Ingest {
                    repository: repository.into(),
                    revision: revision.map(str::to_owned),
                },
                || false,
            ))
    }

    #[test]
    fn busy_ingestion_does_not_queue_or_change_catalog() {
        let server = server(BTreeMap::from([("fixture".into(), PathBuf::from("."))]));
        server.ingest_active.store(true, Ordering::Release);
        assert!(
            ingest(&server, "fixture", None)
                .unwrap_err()
                .contains("busy")
        );
        assert_eq!(server.list_repositories(), "[]");
    }

    #[test]
    fn worker_owns_slot_after_request_is_dropped() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let active = Arc::new(AtomicBool::new(true));
            let slot = IngestSlot(active.clone());
            let (started_tx, started_rx) = std::sync::mpsc::channel();
            let (release_tx, release_rx) = std::sync::mpsc::channel();
            let worker = tokio::task::spawn_blocking(move || {
                let _slot = slot;
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            });
            started_rx.recv().unwrap();
            worker.abort(); // Running blocking work cannot be aborted by Tokio.
            drop(worker);
            assert!(active.load(Ordering::Acquire));
            release_tx.send(()).unwrap();
            while active.load(Ordering::Acquire) {
                tokio::task::yield_now().await;
            }
        });
    }

    #[test]
    fn default_server_denies_paths_urls_and_unknown_aliases() {
        let server = server(BTreeMap::new());
        for name in ["unknown", "/etc", "../repo", "https://example.com/repo"] {
            assert_eq!(
                ingest(&server, name, None).unwrap_err(),
                "Repository is not allowlisted"
            );
        }
        assert_eq!(server.list_repositories(), "[]");
        assert!(
            serde_json::from_value::<Ingest>(json!({"repository":"test","path":"/etc"})).is_err()
        );
    }

    #[test]
    fn local_ingestion_publishes_readable_evidence_and_failures_are_atomic() {
        let temp = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(temp.path()).unwrap();
        let tree_id = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::new(
            "Synthetic Author",
            "synthetic@example.invalid",
            &git2::Time::new(1700000000, 0),
        )
        .unwrap();
        let commit = repo
            .commit(Some("HEAD"), &sig, &sig, "synthetic fixture", &tree, &[])
            .unwrap();
        let local = local_repository(&format!("fixture={}", temp.path().display())).unwrap();
        assert!(local_repository(&format!("../bad={}", temp.path().display())).is_err());
        assert!(local_repository("fixture=https://example.com/repo").is_err());
        let server = server(BTreeMap::from([(local.name, local.path)]));
        let reader = server.clone();
        let cancelled = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(server.ingest(
                Ingest {
                    repository: "fixture".into(),
                    revision: None,
                },
                || true,
            ));
        assert!(cancelled.unwrap_err().contains("cancelled"));
        assert_eq!(reader.list_repositories(), "[]");
        assert!(!server.ingest_active.load(Ordering::Acquire));
        assert!(ingest(&server, "fixture", Some("missing-revision")).is_err());
        assert_eq!(reader.list_repositories(), "[]");
        let meta: Value = serde_json::from_str(&ingest(&server, "fixture", None).unwrap()).unwrap();
        assert_eq!(meta["events"], 1);
        assert_eq!(meta["tip"], format!("sha1:{commit}"));
        let graph = meta["id"].as_str().unwrap().to_owned();
        let rows: Value = serde_json::from_str(
            &reader
                .read_graph(Parameters(Page {
                    graph: graph.clone(),
                    collection: Collection::Events,
                    offset: 0,
                    limit: Some(1),
                }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(rows["total"], 1);
        let event: Value = serde_json::from_str(
            &reader
                .read_event(Parameters(Event {
                    graph,
                    ordinal: rows["items"][0][0].as_u64().unwrap() as usize,
                }))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(event["commit"], format!("sha1:{commit}"));
        assert_eq!(event["author_name_hex"], hex::encode("Synthetic Author"));
        let before = reader.list_repositories();
        assert!(ingest(&server, "fixture", Some("missing-revision")).is_err());
        assert_eq!(before, reader.list_repositories());
    }
}
