use super::*;
use crate::{Store, string};

const RETENTION_LIMIT_MIB: u64 = 512;
const RETENTION_LIMIT_BYTES: u64 = RETENTION_LIMIT_MIB << 20;

#[derive(Debug)]
struct RetentionLimitExceeded(u64);

impl std::fmt::Display for RetentionLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Snapshot data exceeds the {RETENTION_LIMIT_MIB} MiB MCP retention limit ({} bytes measured). Choose a revision with less history or use the local CLI `kaona investigate` for the full capture",
            self.0
        )
    }
}

impl std::error::Error for RetentionLimitExceeded {}

fn check_retained_bytes(bytes: u64) -> Result<()> {
    ensure!(
        bytes <= RETENTION_LIMIT_BYTES,
        RetentionLimitExceeded(bytes)
    );
    Ok(())
}

// Only the byte count is safe to return. Other errors can contain host paths.
fn client_failure(error: &anyhow::Error, fallback: &str, state: &str) -> String {
    match error.downcast_ref::<RetentionLimitExceeded>() {
        Some(limit) => format!("{limit}; {state}"),
        None => format!("{fallback}; {state}"),
    }
}

fn retained_bytes(directory: &Path) -> Result<u64> {
    let mut total = 0_u64;
    for item in fs::read_dir(directory)? {
        let item = item?;
        let kind = item.file_type()?;
        let bytes = if kind.is_dir() {
            retained_bytes(&item.path())?
        } else {
            ensure!(kind.is_file(), "unexpected retained file type");
            item.metadata()?.len()
        };
        total = total.checked_add(bytes).context("store size overflow")?;
    }
    Ok(total)
}

#[derive(clap::Args, Default)]
pub(super) struct Workers {
    /// Explicitly authorize this local WhatTheDiff executable (no client-selected commands).
    #[arg(long)]
    compare_worker: Option<PathBuf>,
    /// Explicitly authorize this local Vajra executable.
    #[arg(long)]
    vajra: Option<PathBuf>,
    /// Authorize authenticated GitHub reads for local alias NAME=OWNER/REPO. Repeatable.
    #[arg(long)]
    allow_github_repository: Vec<String>,
    #[arg(skip)]
    github_next: std::sync::atomic::AtomicI64,
}

impl Workers {
    pub(super) fn validate(&mut self, repositories: &BTreeMap<String, PathBuf>) -> Result<()> {
        for path in [&mut self.compare_worker, &mut self.vajra]
            .into_iter()
            .flatten()
        {
            *path = path.canonicalize().context("resolve operator worker")?;
            ensure!(path.is_file(), "worker must be a file");
        }
        let mut aliases = std::collections::BTreeSet::new();
        for scope in &self.allow_github_repository {
            let (alias, repo) = scope.split_once('=').context("expected NAME=OWNER/REPO")?;
            ensure!(
                repositories.contains_key(alias),
                "GitHub scope requires a local repository alias"
            );
            ensure!(aliases.insert(alias), "duplicate GitHub scope");
            let parts: Vec<_> = repo.split('/').collect();
            ensure!(
                parts.len() == 2
                    && parts.iter().all(|s| !s.is_empty()
                        && s.bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))),
                "invalid GitHub repository scope"
            );
        }
        Ok(())
    }
}

pub(super) struct Retained {
    stage: tempfile::TempDir,
    snapshot: String,
    repository: String,
    reference: String,
    timeline: Option<Value>,
    artifacts: std::collections::BTreeSet<String>,
}
impl Retained {
    fn store(&self) -> Store {
        Store(self.stage.path().join("store"))
    }
    fn fork(&self) -> Result<Self> {
        let stage = tempfile::tempdir()?;
        copy_tree(
            self.stage.path().join("store").as_path(),
            &stage.path().join("store"),
            &mut 0,
        )?;
        Ok(Self {
            stage,
            snapshot: self.snapshot.clone(),
            repository: self.repository.clone(),
            reference: self.reference.clone(),
            timeline: self.timeline.clone(),
            artifacts: self.artifacts.clone(),
        })
    }
    fn blob(&self, id: &str) -> Result<()> {
        let snap = self.store().body("snapshot", &self.snapshot)?;
        let inventory = self
            .store()
            .body("inventory", string(&snap["inventory"])?)?;
        ensure!(
            inventory["entries"]
                .as_array()
                .context("missing inventory")?
                .iter()
                .any(|e| e["type"] == "blob" && e["payload"] == id),
            "payload is not a captured blob"
        );
        Ok(())
    }
}
fn copy_tree(source: &Path, target: &Path, size: &mut u64) -> Result<()> {
    fs::create_dir_all(target)?;
    for item in fs::read_dir(source)? {
        let item = item?;
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_tree(&item.path(), &target.join(item.file_name()), size)?;
        } else {
            ensure!(kind.is_file(), "unexpected retained file type");
            *size = size
                .checked_add(item.metadata()?.len())
                .context("store size overflow")?;
            check_retained_bytes(*size)?;
            fs::copy(item.path(), target.join(item.file_name()))?;
        }
    }
    Ok(())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CaptureRequest {
    pub(super) repository: String,
    pub(super) revision: Option<String>,
    #[serde(default)]
    pub(super) all_refs: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalQuery {
    repository: String,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PayloadQuery {
    /// Session snapshot returned by capture_repository or ingest_repository.
    snapshot: String,
    /// Captured blob payload from inspect_commit. Build and credential records are not accessible.
    payload: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Analysis {
    snapshot: String,
    operation: Operation,
}
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    SnapshotInfo {},
    ListObjects {
        object_type: Option<String>,
        #[serde(default)]
        offset: usize,
        limit: Option<usize>,
    },
    Index {
        /// Optional indexed base snapshot captured in this session.
        base: Option<String>,
        max_changes: Option<usize>,
    },
    History {
        path: String,
        expect: Option<String>,
        max_facts: Option<usize>,
    },
    Replay {
        path: String,
        expect: Option<String>,
    },
    TraceRelease {
        fix: String,
        path: String,
        reference: String,
        max_edges: Option<usize>,
    },
    DeveloperTimeline {
        reference: Option<String>,
        since: Option<String>,
        until: Option<String>,
        #[serde(default)]
        attribution: bool,
        max_commits: Option<usize>,
        /// Captured offline PR observations blob or observations_raw_id returned by github_enrich.
        observations: Option<String>,
    },
    GraphPack {},
    InspectCommit {
        commit: String,
    },
    SearchCommits {
        query: String,
        #[serde(default)]
        offset: usize,
        limit: Option<usize>,
    },
    Architecture {
        before: String,
        after: String,
    },
    CompareJson {
        batches: Vec<Vec<String>>,
    },
    Measure {},
    GithubEnrich {
        pr: Vec<u32>,
        #[serde(default)]
        actions: bool,
        #[serde(default)]
        offline: bool,
    },
}
fn commit_id(value: &str) -> Result<git2::Oid> {
    ensure!(
        value.len() == 40
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "expected 40 lowercase hex digits"
    );
    Ok(git2::Oid::from_str(value)?)
}
fn bounded(value: Option<usize>, default: usize, max: usize) -> Result<usize> {
    let n = value.unwrap_or(default);
    ensure!(
        (1..=max).contains(&n),
        "limit outside supported range 1..={max}"
    );
    Ok(n)
}
fn pack(retained: &Retained, timeline: &Value) -> Result<(String, Publication)> {
    let input = retained.stage.path().join("timeline.json");
    fs::write(&input, serde_json::to_vec(timeline)?)?;
    let packed = crate::graph::pack(&input, &retained.stage.path().join("graphs"))?;
    publish(
        retained.stage.path(),
        Entry {
            sources: Vec::new(),
            repository: retained.repository.clone(),
            reference: string(&timeline["reference"])?.into(),
            file: PathBuf::from(string(&packed["file"])?),
            sha256: string(&packed["sha256"])?.into(),
        },
    )
}
impl EvidenceServer {
    fn slot(&self) -> Result<IngestSlot, String> {
        self.ingest_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| {
                "Repository ingestion busy; retry after the active worker exits".to_string()
            })?;
        Ok(IngestSlot(self.ingest_active.clone()))
    }
    fn snapshot(&self, id: &str) -> Result<Arc<Retained>, String> {
        self.retained
            .read()
            .map_err(|_| "snapshot catalog unavailable")?
            .get(id)
            .cloned()
            .ok_or_else(|| "Unknown session snapshot".into())
    }
    pub(super) fn local_repositories(&self) -> String {
        let snapshots = self.retained.read().expect("snapshot lock poisoned");
        json!(self.repositories.keys().map(|name| json!({"repository":name,
            "snapshots":snapshots.values().filter(|s| s.repository == *name).map(|s|json!({"snapshot":s.snapshot,"reference":s.reference,"timeline_available":s.timeline.is_some()})).collect::<Vec<_>>(),
            "github_enabled":self.workers.allow_github_repository.iter().any(|v| v.split_once('=').is_some_and(|(alias,_)|alias == name)),
            "compare_enabled":self.workers.compare_worker.is_some(),"measure_enabled":self.workers.vajra.is_some()})).collect::<Vec<_>>()).to_string()
    }
    pub(super) async fn refs(&self, q: LocalQuery) -> Result<String, String> {
        let path = self
            .repositories
            .get(&q.repository)
            .cloned()
            .ok_or("Repository is not allowlisted")?;
        let slot = self.slot()?;
        tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let result = || -> Result<String> {
            let limit = bounded(q.limit, 50, 100)?;
            let repo = git2::Repository::open(&path)?;
            let roots = crate::local_roots(&repo)?;
            let end = q.offset.saturating_add(limit).min(roots.records.len());
            let page = roots
                .records
                .get(q.offset..end)
                .context("offset exceeds references")?;
            Ok(json!({"items":page,"total":roots.records.len(),"next_offset":(end<roots.records.len()).then_some(end)}).to_string())
        };
        result().map_err(|_| "Cannot read local references or invalid pagination".into())
        }).await.map_err(|_| "reference worker failed".to_string())?
    }
    pub(super) async fn capture_local(
        &self,
        q: CaptureRequest,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, String> {
        let path = self
            .repositories
            .get(&q.repository)
            .cloned()
            .ok_or("Repository is not allowlisted")?;
        if self
            .retained
            .read()
            .map_err(|_| "snapshot catalog unavailable")?
            .len()
            >= 8
        {
            return Err("Session snapshot limit reached (8); start a new session".into());
        }
        let slot = self.slot()?;
        let (retained, publication, meta, _slot) = tokio::task::spawn_blocking(move || {
            let result = || -> Result<_> {
                ensure!(
                    !q.all_refs || q.revision.is_none(),
                    "all_refs conflicts with revision"
                );
                let stage = tempfile::tempdir()?;
                let revision = q.revision.unwrap_or_else(|| "HEAD".into());
                let captured = crate::capture(
                    &path,
                    &revision,
                    q.all_refs,
                    &Store(stage.path().join("store")),
                )?;
                let snapshot = string(&captured["snapshot"])?.to_owned();
                let store = Store(stage.path().join("store"));
                // Skip restoring history and building a graph if acquisition alone exceeds the limit.
                check_retained_bytes(retained_bytes(&store.0)?)?;
                let selected = if q.all_refs {
                    let restored = tempfile::tempdir()?;
                    let repo = git2::Repository::init_bare(restored.path())?;
                    crate::restore(&store, &snapshot, &repo)?;
                    let body = store.body("snapshot", &snapshot)?;
                    body["roots"]
                        .as_array()
                        .context("missing roots")?
                        .iter()
                        .find_map(|root| {
                            let id = crate::oid(&root["target"]).ok()?;
                            repo.find_object(id, None).ok()?.peel_to_commit().ok()?;
                            String::from_utf8(hex::decode(root["name_hex"].as_str()?).ok()?).ok()
                        })
                } else {
                    Some(revision.clone())
                };
                let timeline = selected
                    .as_ref()
                    .map(|reference| {
                        crate::timeline::local_attribution(
                            store.0.clone(),
                            snapshot.clone(),
                            reference.clone(),
                        )
                    })
                    .transpose()?;
                let retained = Retained {
                    stage,
                    snapshot,
                    repository: q.repository,
                    reference: selected.unwrap_or(revision),
                    timeline,
                    artifacts: Default::default(),
                };
                let publication = retained
                    .timeline
                    .as_ref()
                    .map(|timeline| pack(&retained, timeline))
                    .transpose()?;
                let mut meta = publication
                    .as_ref()
                    .map(|(_, p)| p.meta.clone())
                    .unwrap_or_else(|| {
                        json!({
                            "id":null,"snapshot":retained.snapshot,"repository":retained.repository,
                            "reference":null,"tip":null,"events":0,"nodes":0,"edges":0
                        })
                    });
                for key in ["commits", "roots", "objects"] {
                    meta[key] = captured[key].clone();
                }
                meta["graph_published"] = json!(publication.is_some());
                check_retained_bytes(retained_bytes(retained.stage.path())?)?;
                Ok((retained, publication, meta.to_string(), slot))
            };
            result().map_err(|e| {
                client_failure(&e, "Local repository ingestion failed", "catalog unchanged")
            })
        })
        .await
        .map_err(|_| "ingestion worker failed".to_string())??;
        let mut catalog = self.catalog.write().map_err(|_| "catalog unavailable")?;
        let mut snapshots = self
            .retained
            .write()
            .map_err(|_| "snapshot catalog unavailable")?;
        if cancelled() {
            return Err("Repository ingestion cancelled; catalog unchanged".into());
        }
        if let Some((id, _)) = &publication
            && catalog.len() >= 32
            && !catalog.contains_key(id)
        {
            return Err("Session graph limit reached (32)".into());
        }
        snapshots
            .entry(retained.snapshot.clone())
            .or_insert_with(|| Arc::new(retained));
        if let Some((id, publication)) = publication {
            catalog.entry(id).or_insert_with(|| Arc::new(publication));
        }
        Ok(meta)
    }
    pub(super) async fn analyze(
        &self,
        q: Analysis,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, String> {
        let original = self.snapshot(&q.snapshot)?;
        let base = match &q.operation {
            Operation::Index { base: Some(id), .. } => Some(self.snapshot(id)?),
            _ => None,
        };
        match &q.operation {
            Operation::Measure {} if self.workers.vajra.is_none() => return Err("Vajra disabled; operator must configure --vajra".into()),
            Operation::CompareJson { .. } if self.workers.compare_worker.is_none() => return Err("Comparison disabled; operator must configure --compare-worker".into()),
            Operation::GithubEnrich { .. } if !self.workers.allow_github_repository.iter().any(|s|s.split_once('=').is_some_and(|(alias,_)|alias == original.repository)) => return Err("GitHub access disabled for this alias; operator must configure --allow-github-repository".into()),
            _ => {}
        }
        let failure = match &q.operation {
            Operation::History { .. } => {
                "History failed; index this snapshot first, use a literal relative path and valid limits/digest"
            }
            Operation::DeveloperTimeline { .. } => {
                "Timeline failed; check captured reference, date window, observation binding and commit limit"
            }
            Operation::TraceRelease { .. } => {
                "Release trace failed; check captured ref, full fix OID, relative path and edge limit"
            }
            Operation::Index { .. } => {
                "Index failed; check indexed base snapshot and path-change budget"
            }
            _ => "Snapshot analysis failed; check inputs and documented limits",
        };
        let slot = self.slot()?;
        if matches!(&q.operation, Operation::GithubEnrich { offline: false, .. }) {
            let now = chrono::Utc::now().timestamp();
            let next = self.workers.github_next.load(Ordering::Acquire);
            if now < next {
                return Err(
                    "Online GitHub calls paused; wait at least 60 seconds between attempts".into(),
                );
            }
            self.workers
                .github_next
                .compare_exchange(
                    next,
                    now.saturating_add(60),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .map_err(|_| "Online GitHub admission changed; retry later".to_string())?;
        }
        let workers = self.workers.clone();
        let (retained, result, publication, _slot) = tokio::task::spawn_blocking(move || {
            let result = || -> Result<_> {
                let mut retained = original.fork()?;
                let (value, publication) = retained.run(q.operation, &workers, base.as_deref())?;
                check_retained_bytes(retained_bytes(retained.stage.path())?)?;
                let text = serde_json::to_string(&value)?;
                ensure!(
                    text.len() <= 4 << 20,
                    "analysis exceeds 4 MiB; narrow the query"
                );
                Ok((retained, text, publication, slot))
            };
            result().map_err(|e| {
                eprintln!("Snapshot analysis failed: {e:#}");
                client_failure(&e, failure, "session unchanged")
            })
        })
        .await
        .map_err(|_| "analysis worker failed".to_string())??;
        let mut catalog = self.catalog.write().map_err(|_| "catalog unavailable")?;
        let mut snapshots = self
            .retained
            .write()
            .map_err(|_| "snapshot catalog unavailable")?;
        if cancelled() {
            return Err("Snapshot analysis cancelled; session unchanged".into());
        }
        if let Some((id, _)) = &publication
            && catalog.len() >= 32
            && !catalog.contains_key(id)
        {
            return Err("Session graph limit reached (32)".into());
        }
        snapshots.insert(retained.snapshot.clone(), Arc::new(retained));
        if let Some((id, p)) = publication {
            catalog.entry(id).or_insert_with(|| Arc::new(p));
        }
        Ok(result)
    }
    pub(super) async fn payload(&self, q: PayloadQuery) -> Result<String, String> {
        let retained = self.snapshot(&q.snapshot)?;
        let slot = self.slot()?;
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            let read = || -> Result<String> {
                if !retained.artifacts.contains(&q.payload) {
                    retained.blob(&q.payload)?;
                }
                let bytes = retained
                    .store()
                    .bounded_raw(&q.payload, 128 << 10)?
                    .context("blob exceeds 128 KiB")?;
                Ok(
                    json!({"payload":q.payload,"encoding":"hex","bytes":hex::encode(bytes)})
                        .to_string(),
                )
            };
            read().map_err(|_| "Unknown captured blob or blob exceeds 128 KiB".into())
        })
        .await
        .map_err(|_| "payload worker failed".to_string())?
    }
}
impl Retained {
    fn run(
        &mut self,
        operation: Operation,
        workers: &Workers,
        base_snapshot: Option<&Retained>,
    ) -> Result<(Value, Option<(String, Publication)>)> {
        let store = self.store();
        let snap = &self.snapshot;
        let value = match operation {
            Operation::SnapshotInfo {} => {
                let body = store.body("snapshot", snap)?;
                json!({"snapshot":snap,"repository":self.repository,"roots":body["roots"],"coverage":body["coverage"],"object_format":body["object_format"]})
            }
            Operation::ListObjects {
                object_type,
                offset,
                limit,
            } => {
                if let Some(kind) = &object_type {
                    ensure!(
                        ["commit", "tree", "blob", "tag"].contains(&kind.as_str()),
                        "unknown Git object type"
                    );
                }
                let body = store.body("snapshot", snap)?;
                let inventory = store.body("inventory", string(&body["inventory"])?)?;
                let entries: Vec<_> = inventory["entries"]
                    .as_array()
                    .context("missing inventory")?
                    .iter()
                    .filter(|e| object_type.as_ref().is_none_or(|kind| e["type"] == *kind))
                    .collect();
                let end = offset
                    .saturating_add(bounded(limit, 50, 100)?)
                    .min(entries.len());
                let page = entries
                    .get(offset..end)
                    .context("offset exceeds inventory")?;
                json!({"items":page,"total":entries.len(),"next_offset":(end<entries.len()).then_some(end)})
            }
            Operation::Index { max_changes, base } => {
                if let Some(base) = base_snapshot {
                    let body = base.store().get("snapshot", &base.snapshot)?;
                    ensure!(
                        store.put("snapshot", &body)? == base.snapshot,
                        "base snapshot mismatch"
                    );
                    let index = base
                        .store()
                        .0
                        .join("indexes")
                        .join(format!("{}.sqlite", base.snapshot));
                    check_retained_bytes(fs::metadata(&index)?.len())?;
                    let directory = store.0.join("indexes");
                    fs::create_dir_all(&directory)?;
                    fs::copy(index, directory.join(format!("{}.sqlite", base.snapshot)))?;
                }
                crate::index::build(
                    &store,
                    snap,
                    bounded(max_changes, 1_000_000, 10_000_000)?,
                    base.as_deref(),
                )?
            }
            Operation::History {
                path,
                expect,
                max_facts,
            } => crate::index::query(
                &store,
                snap,
                Path::new(&path),
                expect,
                bounded(max_facts, 1000, 100_000)?,
            )?,
            Operation::Replay { path, expect } => {
                crate::replay(&store, snap, Path::new(&path), expect)?
            }
            Operation::TraceRelease {
                fix,
                path,
                reference,
                max_edges,
            } => crate::trace::release(
                &store,
                snap,
                commit_id(&fix)?,
                Path::new(&path),
                &reference,
                bounded(max_edges, 100_000, 1_000_000)?,
            )?,
            Operation::DeveloperTimeline {
                reference,
                since,
                until,
                attribution,
                max_commits,
                observations,
            } => {
                ensure!(
                    !attribution || observations.is_none(),
                    "attribution conflicts with PR observations"
                );
                if let Some(id) = &observations
                    && !self.artifacts.contains(id)
                {
                    self.blob(id)?;
                }
                let timeline = crate::timeline::run(crate::timeline::Options {
                    store: store.0.clone(),
                    snapshot: snap.clone(),
                    reference: reference.unwrap_or_else(|| self.reference.clone()),
                    since: since.map(|s| s.parse()).transpose()?,
                    until: until.map(|s| s.parse()).transpose()?,
                    attribution,
                    max_commits: bounded(max_commits, 100_000, 1_000_000)?,
                    pr_records: None,
                    pr_records_id: observations,
                })?;
                self.timeline = Some(timeline.clone());
                timeline
            }
            Operation::GraphPack {} => {
                let timeline = self
                    .timeline
                    .as_ref()
                    .context("generate a timeline first")?;
                let (id, publication) = pack(self, timeline)?;
                return Ok((publication.meta.clone(), Some((id, publication))));
            }
            Operation::InspectCommit { commit } => self.commits(Some(&commit), "", 0, 1)?,
            Operation::SearchCommits {
                query,
                offset,
                limit,
            } => {
                ensure!(query.len() <= 1024, "search query exceeds 1024 bytes");
                self.commits(None, &query, offset, bounded(limit, 50, 100)?)?
            }
            Operation::Architecture { before, after } => {
                self.blob(&before)?;
                self.blob(&after)?;
                crate::architecture::Investigator {
                    store,
                    before,
                    after,
                }
                .compare()?
            }
            Operation::CompareJson { batches } => {
                let worker = workers
                    .compare_worker
                    .as_ref()
                    .context("compare worker disabled")?;
                ensure!((1..=32).contains(&batches.len()), "expected 1..=32 batches");
                let mut args = Vec::new();
                for batch in batches {
                    ensure!((2..=16).contains(&batch.len()), "expected 2..=16 payloads");
                    for id in &batch {
                        self.blob(id)?;
                    }
                    args.push(batch.join(","));
                }
                crate::compare::run(&store, worker, &args)?
            }
            Operation::Measure {} => crate::measure::parent_counts(
                &store,
                snap,
                workers.vajra.as_ref().context("Vajra disabled")?,
            )?,
            Operation::GithubEnrich {
                pr,
                actions,
                offline,
            } => {
                let repository = workers
                    .allow_github_repository
                    .iter()
                    .filter_map(|s| s.split_once('='))
                    .find(|(alias, _)| *alias == self.repository)
                    .context("GitHub access disabled for this alias")?
                    .1;
                let timeline = self
                    .timeline
                    .as_ref()
                    .context("generate a developer timeline first")?;
                let input = self.stage.path().join("github-timeline.json");
                fs::write(&input, serde_json::to_vec(timeline)?)?;
                let mut enriched = crate::github::run(crate::github::Options {
                    store: store.0.clone(),
                    timeline: input,
                    repository: repository.into(),
                    pr,
                    actions,
                    offline,
                })?;
                let id = store.put("raw", &serde_json::to_vec(&enriched)?)?;
                self.artifacts.insert(id.clone());
                enriched["observations_raw_id"] = json!(id);
                enriched
            }
        };
        for key in ["details_raw_id", "receipt_raw_id", "raw_response"] {
            if let Some(id) = value[key].as_str() {
                self.artifacts.insert(id.to_owned());
            }
        }
        if let Some(batches) = value["result"]["batches"].as_array() {
            for batch in batches {
                if let Some(id) = batch["report_raw_id"].as_str() {
                    self.artifacts.insert(id.to_owned());
                }
            }
        }
        Ok((value, None))
    }
    fn commits(
        &self,
        selected: Option<&str>,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> Result<Value> {
        let temp = tempfile::tempdir()?;
        let repo = git2::Repository::init_bare(temp.path())?;
        let roots = crate::restore(&self.store(), &self.snapshot, &repo)?;
        let mut ids =
            crate::commit_walk(&repo, roots)?.collect::<std::result::Result<Vec<_>, _>>()?;
        ids.sort();
        if let Some(id) = selected {
            let oid = commit_id(id)?;
            ensure!(ids.binary_search(&oid).is_ok(), "commit outside snapshot");
            ids = vec![oid];
        }
        let mut matches = Vec::new();
        for id in ids {
            let commit = repo.find_commit(id)?;
            let message = String::from_utf8_lossy(commit.message_bytes());
            if !message.contains(query) {
                continue;
            }
            matches.push(id);
        }
        let end = offset.saturating_add(limit).min(matches.len());
        let page = matches.get(offset..end).context("offset exceeds commits")?;
        let inventory = self.store().body(
            "inventory",
            string(&self.store().body("snapshot", &self.snapshot)?["inventory"])?,
        )?;
        let payloads: BTreeMap<_, _> = inventory["entries"]
            .as_array()
            .context("missing inventory")?
            .iter()
            .filter_map(|e| Some((e["oid"].as_str()?, &e["payload"])))
            .collect();
        let mut items = Vec::new();
        for id in page {
            let c = repo.find_commit(*id)?;
            let mut item = json!({"commit":id.to_string(),"message_hex":hex::encode(c.message_bytes()),"author_name_hex":hex::encode(c.author().name_bytes()),"committer_unix":c.time().seconds(),"parents":c.parent_ids().map(|p|p.to_string()).collect::<Vec<_>>()});
            if selected.is_some() {
                let mut files = Vec::new();
                c.tree()?.walk(git2::TreeWalkMode::PreOrder, |root, entry| {
                    if entry.kind() == Some(git2::ObjectType::Blob) {
                        let oid = crate::tagged(entry.id());
                        let payload = payloads.get(oid.as_str());
                        files.push(json!({"path_prefix":root,"name_hex":hex::encode(entry.name_bytes()),"object":oid,"payload":payload}));
                    }
                    if files.len() > 10_000 { git2::TreeWalkResult::Abort } else { git2::TreeWalkResult::Ok }
                })?;
                ensure!(files.len() <= 10_000, "commit exceeds file limit");
                item["files"] = json!(files);
            }
            items.push(item);
        }
        Ok(
            json!({"items":items,"total":matches.len(),"next_offset":(end<matches.len()).then_some(end)}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, EvidenceServer, String) {
        let dir = tempfile::tempdir().unwrap();
        let repo = git2::Repository::init(dir.path()).unwrap();
        fs::write(dir.path().join("module.py"), b"def existing(): pass\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("module.py")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = git2::Signature::new(
            "Synthetic",
            "synthetic@example.invalid",
            &git2::Time::new(1_700_000_000, 0),
        )
        .unwrap();
        let first = repo
            .commit(Some("HEAD"), &sig, &sig, "first synthetic", &tree, &[])
            .unwrap();
        fs::write(
            dir.path().join("module.py"),
            b"def existing(): pass\ndef added(): pass\n",
        )
        .unwrap();
        index.add_path(Path::new("module.py")).unwrap();
        let tree_id = index.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let parent = repo.find_commit(first).unwrap();
        let second = repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "second synthetic",
                &tree,
                &[&parent],
            )
            .unwrap();
        repo.reference("refs/tags/release", second, false, "synthetic")
            .unwrap();
        let server = EvidenceServer {
            catalog: Arc::new(RwLock::new(BTreeMap::new())),
            retained: Arc::new(RwLock::new(BTreeMap::new())),
            repositories: Arc::new(BTreeMap::from([("fixture".into(), dir.path().into())])),
            ingest_active: Arc::new(AtomicBool::new(false)),
            workers: Arc::new(Workers::default()),
        };
        (dir, server, second.to_string())
    }
    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }
    async fn capture(server: &EvidenceServer) -> Value {
        serde_json::from_str(
            &server
                .capture_local(
                    CaptureRequest {
                        repository: "fixture".into(),
                        revision: None,
                        all_refs: true,
                    },
                    || false,
                )
                .await
                .unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn retention_limit_counts_nested_files_and_only_exposes_the_size_error() {
        let stage = tempfile::tempdir().unwrap();
        let store = stage.path().join("store");
        fs::create_dir(&store).unwrap();
        fs::File::create(store.join("private-name"))
            .unwrap()
            .set_len(RETENTION_LIMIT_BYTES)
            .unwrap();
        check_retained_bytes(retained_bytes(stage.path()).unwrap()).unwrap();
        fs::write(stage.path().join("graph"), [0u8; 8]).unwrap();
        let error = check_retained_bytes(retained_bytes(stage.path()).unwrap()).unwrap_err();
        let message = client_failure(&error, "Capture failed", "catalog unchanged");
        assert!(message.contains("512 MiB") && message.contains("536870920 bytes"));
        assert!(message.contains("kaona investigate") && message.ends_with("catalog unchanged"));
        let other = anyhow::anyhow!("cannot read private-name");
        assert_eq!(
            client_failure(&other, "Capture failed", "catalog unchanged"),
            "Capture failed; catalog unchanged"
        );
    }
    async fn run(
        server: &EvidenceServer,
        snapshot: &str,
        operation: Value,
    ) -> Result<Value, String> {
        let q = serde_json::from_value(json!({"snapshot":snapshot,"operation":operation})).unwrap();
        server
            .analyze(q, || false)
            .await
            .map(|s| serde_json::from_str(&s).unwrap())
    }
    #[test]
    fn retained_history_replay_release_and_cleanup_survive_source_removal() {
        runtime().block_on(async {
            let (source,server,commit) = fixture();
            let meta = capture(&server).await;
            let snapshot = meta["snapshot"].as_str().unwrap();
            source.close().unwrap();
            run(&server,snapshot,json!({"kind":"index"})).await.unwrap();
            let history = run(&server,snapshot,json!({"kind":"history","path":"module.py"})).await.unwrap();
            assert_eq!(history["result"]["facts"].as_array().unwrap().len(),2);
            let replay = run(&server,snapshot,json!({"kind":"replay","path":"module.py","expect":history["digest"]})).await.unwrap();
            assert_eq!(history,replay);
            assert!(run(&server,snapshot,json!({"kind":"trace_release","fix":commit,"path":"module.py","reference":"refs/tags/release"})).await.is_ok());
            for path in ["../etc/passwd","/etc/passwd"] {
                assert!(run(&server,snapshot,json!({"kind":"replay","path":path})).await.is_err());
            }
            let retained_path = server.snapshot(snapshot).unwrap().stage.path().to_owned();
            assert!(retained_path.exists());
            drop(server);
            assert!(!retained_path.exists());
        });
    }
    #[test]
    fn cancelled_analysis_does_not_publish_index_or_replace_retained_store() {
        runtime().block_on(async {
            let (_source, server, _) = fixture();
            let meta = capture(&server).await;
            let snapshot = meta["snapshot"].as_str().unwrap();
            let old = server.snapshot(snapshot).unwrap();
            let q =
                serde_json::from_value(json!({"snapshot":snapshot,"operation":{"kind":"index"}}))
                    .unwrap();
            assert!(
                server
                    .analyze(q, || true)
                    .await
                    .unwrap_err()
                    .contains("cancelled")
            );
            assert!(Arc::ptr_eq(&old, &server.snapshot(snapshot).unwrap()));
            assert!(!old.store().0.join("indexes").exists());
            assert!(
                run(
                    &server,
                    snapshot,
                    json!({"kind":"history","path":"module.py"})
                )
                .await
                .is_err()
            );
            assert!(!server.ingest_active.load(Ordering::Acquire));
        });
    }
    #[test]
    fn commit_search_blob_authorization_architecture_and_session_isolation() {
        runtime().block_on(async {
            let (_source,server,commit) = fixture();
            let meta = capture(&server).await;
            let snapshot = meta["snapshot"].as_str().unwrap();
            let results = run(&server,snapshot,json!({"kind":"search_commits","query":"synthetic","limit":1})).await.unwrap();
            assert_eq!(results["total"],2); assert_eq!(results["next_offset"],1);
            let inspected = run(&server,snapshot,json!({"kind":"inspect_commit","commit":commit})).await.unwrap();
            let blob = inspected["items"][0]["files"][0]["payload"].as_str().unwrap();
            assert!(server.payload(PayloadQuery{snapshot:snapshot.into(),payload:blob.into()}).await.unwrap().contains(&hex::encode("def existing(): pass\ndef added(): pass\n")));
            let architecture = run(&server,snapshot,json!({"kind":"architecture","before":blob,"after":blob})).await.unwrap();
            assert_eq!(architecture["status"],"measured"); assert_eq!(architecture["added_count"],0);
            let details = architecture["details_raw_id"].as_str().unwrap();
            assert!(server.payload(PayloadQuery{snapshot:snapshot.into(),payload:details.into()}).await.is_ok());
            let retained = server.snapshot(snapshot).unwrap();
            let acq = retained.store().body("acquisition",string(&retained.store().body("snapshot",snapshot).unwrap()["acquisition"]).unwrap()).unwrap();
            let build = string(&acq["backend"]["build"]).unwrap();
            assert!(server.payload(PayloadQuery{snapshot:snapshot.into(),payload:build.into()}).await.is_err());
            assert!(run(&server,snapshot,json!({"kind":"architecture","before":build,"after":blob})).await.is_err());
            let (_other_source,other,_) = fixture();
            assert!(run(&other,snapshot,json!({"kind":"search_commits","query":""})).await.unwrap_err().contains("Unknown session"));
            assert!(other.payload(PayloadQuery{snapshot:snapshot.into(),payload:blob.into()}).await.is_err());
            assert!(run(&server,snapshot,json!({"kind":"inspect_commit","commit":"0000000000000000000000000000000000000000"})).await.is_err());
        });
    }
    #[test]
    fn timeline_graph_pack_and_default_denied_integrations() {
        runtime().block_on(async {
            let (_source,server,_) = fixture();
            let meta = capture(&server).await;
            let snapshot = meta["snapshot"].as_str().unwrap();
            let timeline = run(&server,snapshot,json!({"kind":"developer_timeline","attribution":true,"since":"2023-11-14","until":"2023-11-14"})).await.unwrap();
            assert_eq!(timeline["commits_in_window"],2);
            let packed = run(&server,snapshot,json!({"kind":"graph_pack"})).await.unwrap();
            assert_eq!(packed["events"],2);
            assert!(server.publication(packed["id"].as_str().unwrap()).is_ok());
            for operation in [json!({"kind":"measure"}),json!({"kind":"compare_json","batches":[]}),json!({"kind":"github_enrich","pr":[1]})] {
                assert!(run(&server,snapshot,operation).await.is_err());
            }
            assert!(run(&server,snapshot,json!({"kind":"developer_timeline","since":"2024-02-30"})).await.is_err());
            assert!(run(&server,snapshot,json!({"kind":"index","max_changes":0})).await.is_err());
            assert!(serde_json::from_value::<Analysis>(json!({"snapshot":snapshot,"operation":{"kind":"measure","command":"/bin/sh"}})).is_err());
            let roots:Value = serde_json::from_str(&server.refs(LocalQuery{repository:"fixture".into(),offset:0,limit:Some(1)}).await.unwrap()).unwrap();
            assert_eq!(roots["items"].as_array().unwrap().len(),1);
            assert!(roots["total"].as_u64().unwrap() >= 3);
            assert!(!server.local_repositories().contains("/"));
        });
    }
    #[test]
    fn all_refs_handles_missing_head_and_explicit_noncommit_coverage() {
        runtime().block_on(async {
            let (source, mut server, _) = fixture();
            git2::Repository::open(source.path())
                .unwrap()
                .set_head("refs/heads/unborn")
                .unwrap();
            let meta = capture(&server).await;
            assert_eq!(meta["graph_published"], true);
            assert!(
                meta["reference"]
                    .as_str()
                    .unwrap()
                    .starts_with("refs/heads/")
            );
            let bare = tempfile::tempdir().unwrap();
            let repo = git2::Repository::init_bare(bare.path()).unwrap();
            let blob = repo.blob(b"synthetic noncommit root").unwrap();
            repo.reference("refs/tags/blob", blob, false, "synthetic")
                .unwrap();
            server.repositories =
                Arc::new(BTreeMap::from([("fixture".into(), bare.path().into())]));
            let before = server.list_repositories();
            let meta = capture(&server).await;
            assert_eq!(meta["commits"], 0);
            assert_eq!(meta["objects"], 1);
            assert_eq!(meta["graph_published"], false);
            assert!(meta["id"].is_null());
            assert_eq!(server.list_repositories(), before);
            let snapshot = meta["snapshot"].as_str().unwrap();
            let objects = run(
                &server,
                snapshot,
                json!({"kind":"list_objects","object_type":"blob"}),
            )
            .await
            .unwrap();
            assert_eq!(objects["total"], 1);
            assert!(
                server
                    .payload(PayloadQuery {
                        snapshot: snapshot.into(),
                        payload: objects["items"][0]["payload"].as_str().unwrap().into()
                    })
                    .await
                    .is_ok()
            );
            let info = run(&server, snapshot, json!({"kind":"snapshot_info"}))
                .await
                .unwrap();
            assert_eq!(info["repository"], "fixture");
            assert!(
                !info
                    .to_string()
                    .contains(&bare.path().display().to_string())
            );
            assert_eq!(
                run(&server, snapshot, json!({"kind":"index"}))
                    .await
                    .unwrap()["commits"],
                0
            );
            assert_eq!(
                run(
                    &server,
                    snapshot,
                    json!({"kind":"search_commits","query":""})
                )
                .await
                .unwrap()["total"],
                0
            );
            assert!(
                run(&server, snapshot, json!({"kind":"graph_pack"}))
                    .await
                    .is_err()
            );
        });
    }
    #[test]
    fn github_attempt_cooldown_survives_failed_staging_without_network() {
        runtime().block_on(async {
            let (_source, mut server, _) = fixture();
            server.workers = Arc::new(Workers {
                allow_github_repository: vec!["fixture=synthetic/fixture".into()],
                ..Default::default()
            });
            let meta = capture(&server).await;
            let snapshot = meta["snapshot"].as_str().unwrap();
            let original = server.snapshot(snapshot).unwrap();
            assert!(
                run(&server, snapshot, json!({"kind":"github_enrich","pr":[]}))
                    .await
                    .is_err()
            );
            assert!(Arc::ptr_eq(&original, &server.snapshot(snapshot).unwrap()));
            assert!(
                run(&server, snapshot, json!({"kind":"github_enrich","pr":[1]}))
                    .await
                    .unwrap_err()
                    .contains("paused")
            );
            assert!(
                !run(
                    &server,
                    snapshot,
                    json!({"kind":"github_enrich","pr":[],"offline":true})
                )
                .await
                .unwrap_err()
                .contains("paused")
            );
            assert!(!server.ingest_active.load(Ordering::Acquire));
        });
    }
    #[test]
    fn operator_scopes_require_existing_aliases_unique_bindings_and_real_workers() {
        for invalid in [
            "abc",
            "ABCDABCDABCDABCDABCDABCDABCDABCDABCDABCD",
            "sha1:1234",
        ] {
            assert!(commit_id(invalid).is_err());
        }
        let aliases = BTreeMap::from([("fixture".into(), PathBuf::from("."))]);
        for scope in [
            "fixture=https://github.com/owner/repo",
            "unknown=owner/repo",
            "fixture=owner",
            "fixture=owner/repo/extra",
        ] {
            let mut workers = Workers {
                allow_github_repository: vec![scope.into()],
                ..Default::default()
            };
            assert!(workers.validate(&aliases).is_err());
        }
        let mut workers = Workers {
            allow_github_repository: vec!["fixture=owner/repo".into()],
            ..Default::default()
        };
        assert!(workers.validate(&aliases).is_ok());
        workers
            .allow_github_repository
            .push("fixture=other/repo".into());
        assert!(workers.validate(&aliases).is_err());
        workers = Workers {
            compare_worker: Some("/does/not/exist".into()),
            ..Default::default()
        };
        assert!(workers.validate(&aliases).is_err());
    }
}
