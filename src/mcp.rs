//! Serve only operator-published graph artifacts. No user-supplied filesystem paths.
use anyhow::{Context, Result, ensure};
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
    sync::Arc,
};

#[derive(clap::Args)]
pub struct Options {
    /// JSON list of repository, reference, file (relative to catalog) and sha256.
    #[arg(long)]
    catalog: Option<PathBuf>,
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
type Catalog = Arc<BTreeMap<String, Publication>>;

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
            catalog.insert(id, p).is_none(),
            "duplicate graph in catalog"
        );
    }
    let server = EvidenceServer {
        catalog: Arc::new(catalog),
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
    fn publication(&self, id: &str) -> Result<&Publication, String> {
        self.catalog
            .get(id)
            .ok_or_else(|| "Unknown published graph".into())
    }
}

#[tool_router]
impl EvidenceServer {
    /// List published repositories with their graph IDs, snapshot IDs, reference and coverage counts.
    #[tool(annotations(
        read_only_hint = true,
        destructive_hint = false,
        idempotent_hint = true,
        open_world_hint = false
    ))]
    fn list_repositories(&self) -> String {
        json!(self.catalog.values().map(|p| &p.meta).collect::<Vec<_>>()).to_string()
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
