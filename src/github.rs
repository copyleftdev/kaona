//! Git supplies the population. GitHub supplies explicitly selected, timestamped observations.
use crate::{Store, store::digest, string};
use anyhow::{Context, Result, ensure};
use chrono::Utc;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    pub(crate) store: PathBuf,
    /// Output of kaona developer-timeline.
    #[arg(long)]
    pub(crate) timeline: PathBuf,
    /// Exact GitHub owner/name.
    #[arg(long)]
    pub(crate) repository: String,
    /// One to eight PR numbers from the input timeline.
    #[arg(long, required = true, value_delimiter = ',')]
    pub(crate) pr: Vec<u32>,
    /// Include up to eight check suites and any linked Actions runs on each merge commit.
    #[arg(long)]
    pub(crate) actions: bool,
    /// Read retained responses only.
    #[arg(long)]
    pub(crate) offline: bool,
}

const FIELDS: &str = "number url createdAt mergedAt author{login} mergedBy{login} mergeCommit{oid}
 reviews(first:5){totalCount pageInfo{hasNextPage} nodes{author{login} state submittedAt}}
 closingIssuesReferences(first:3){totalCount pageInfo{hasNextPage} nodes{number url}}";

const ACTIONS: &str = "mergeCommit{checkSuites(first:8){totalCount pageInfo{hasNextPage}
 nodes{app{slug} status conclusion workflowRun{runNumber url workflow{name}}}}}";

fn publish(path: &Path, value: &str) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().context("missing cache directory")?)?;
    temp.write_all(value.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn selected(timeline: &Value, numbers: &BTreeSet<u32>) -> Result<BTreeMap<u32, BTreeSet<String>>> {
    ensure!(
        timeline["algorithm"] == "kilo.developer-timeline.v1",
        "expected a developer timeline"
    );
    let mut selected = BTreeMap::<u32, BTreeSet<String>>::new();
    for event in timeline["events"]
        .as_array()
        .context("missing timeline events")?
    {
        if let Some(n) = event["pr_number_text"]
            .as_str()
            .and_then(|s| s.parse::<u32>().ok())
            && numbers.contains(&n)
        {
            selected
                .entry(n)
                .or_default()
                .insert(string(&event["commit"])?.to_owned());
        }
    }
    ensure!(
        selected.len() == numbers.len(),
        "one or more requested PRs absent from timeline"
    );
    Ok(selected)
}

fn cache_path(dir: &Path, repo: &str, n: u32, fields: &str) -> PathBuf {
    dir.join(digest(
        "github-query",
        &serde_json::to_vec(&(repo, n, fields)).expect("string tuple"),
    ))
}

fn fetch(
    store: &Store,
    dir: &Path,
    repo: &str,
    numbers: &[u32],
    selection: &str,
) -> Result<String> {
    let cooldown = dir.join("next-request");
    let now = Utc::now().timestamp();
    if cooldown.exists() {
        let until: i64 = fs::read_to_string(&cooldown)?.parse()?;
        ensure!(
            now >= until,
            "GitHub requests paused until Unix time {until}"
        );
    }
    let (owner, name) = repo.split_once('/').context("expected owner/name")?;
    let fields = numbers
        .iter()
        .map(|n| format!("p{n}:pullRequest(number:{n}){{{selection}}}"))
        .collect::<Vec<_>>()
        .join("\n");
    let query = format!(
        "query Kilo($owner:String!,$name:String!){{repository(owner:$owner,name:$name){{nameWithOwner {fields}}} rateLimit{{cost remaining resetAt}}}}"
    );
    publish(&cooldown, &(now + 60).to_string())?;
    let output = Command::new("gh")
        .args([
            "api",
            "graphql",
            "--hostname",
            "github.com",
            "--include",
            "-f",
            &format!("query={query}"),
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("name={name}"),
        ])
        .env("GH_PROMPT_DISABLED", "1")
        .output()
        .context("run authenticated gh CLI")?;
    let response = std::str::from_utf8(&output.stdout)?;
    let (headers, body) = response
        .split_once("\r\n\r\n")
        .or_else(|| response.split_once("\n\n"))
        .context("missing GitHub HTTP response")?;
    let header = |key: &str| {
        headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .and_then(|(_, v)| v.trim().parse::<i64>().ok())
    };
    let now = Utc::now().timestamp();
    let mut next = now.saturating_add(header("retry-after").unwrap_or(0).max(2));
    if header("x-ratelimit-remaining").is_some_and(|n| n < 100) {
        next = next.max(header("x-ratelimit-reset").unwrap_or(now + 3600));
    }
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let ok = output.status.success()
        && parsed["errors"].is_null()
        && parsed["data"]["repository"]["nameWithOwner"]
            .as_str()
            .is_some_and(|r| r.eq_ignore_ascii_case(repo));
    if !ok {
        next = next.max(now + 60);
    }
    publish(&cooldown, &next.to_string())?;
    let raw = store.put("raw", body.as_bytes())?;
    let id = store.record(
        "github-observation",
        json!({"repository":repo,"query":query,"numbers":numbers,
        "response_raw":raw,"captured_at":crate::stamp(),"rate":parsed["data"]["rateLimit"]}),
    )?;
    ensure!(
        ok,
        "incomplete GitHub response retained as {id}; no retry, next request after {next}"
    );
    Ok(id)
}

pub fn run(opts: Options) -> Result<Value> {
    let numbers: BTreeSet<_> = opts.pr.into_iter().collect();
    ensure!(
        (1..=8).contains(&numbers.len()) && !numbers.contains(&0),
        "select 1–8 positive PR numbers"
    );
    let repo = opts.repository.to_ascii_lowercase();
    let parts: Vec<_> = repo.split('/').collect();
    ensure!(
        parts.len() == 2
            && parts.iter().all(|s| !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))),
        "invalid repository name"
    );
    let timeline: Value = serde_json::from_reader(fs::File::open(opts.timeline)?)?;
    let selected = selected(&timeline, &numbers)?;
    let tip = crate::oid(&timeline["tip"])?;
    let store = Store(opts.store);
    store.body("snapshot", string(&timeline["snapshot"])?)?;
    let dir = store.0.join("github-cache-v1");
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))?;
    lock.try_lock()
        .context("another enrichment is active in this store")?;
    let selection = if opts.actions {
        format!("{FIELDS} {ACTIONS}")
    } else {
        FIELDS.to_owned()
    };
    let missing: Vec<_> = numbers
        .iter()
        .copied()
        .filter(|n| !cache_path(&dir, &repo, *n, &selection).exists())
        .collect();
    let mut requests = 0;
    if !missing.is_empty() && !opts.offline {
        let id = fetch(&store, &dir, &repo, &missing, &selection)?;
        requests = 1;
        for n in &missing {
            publish(&cache_path(&dir, &repo, *n, &selection), &id)?;
        }
    }
    let mut prs = Vec::new();
    let mut coverage = Vec::new();
    let mut observations = Map::new();
    for (number, commits) in selected {
        let path = cache_path(&dir, &repo, number, &selection);
        if !path.exists() {
            coverage.push(json!({"number":number,"status":"offline_cache_miss"}));
            continue;
        }
        let id = fs::read_to_string(path)?;
        let receipt = store.body("github-observation", &id)?;
        ensure!(
            receipt["repository"] == repo
                && receipt["numbers"]
                    .as_array()
                    .context("invalid cached request")?
                    .contains(&json!(number)),
            "cache binding mismatch"
        );
        let response: Value =
            serde_json::from_slice(&store.get("raw", string(&receipt["response_raw"])?)?)?;
        let alias = format!("p{number}");
        let node = &response["data"]["repository"][&alias];
        observations.insert(id.clone(), receipt.clone());
        let evidence = json!({"observation":id,"raw":receipt["response_raw"],"pointer":format!("/data/repository/{alias}")});
        let exact = node["mergeCommit"]["oid"]
            .as_str()
            .is_some_and(|s| commits.contains(&format!("sha1:{s}")));
        let status = if node.is_null() {
            "unavailable"
        } else if !exact {
            "merge_oid_mismatch"
        } else if node["author"]["login"].is_null() || node["mergedBy"]["login"].is_null() {
            "unavailable_actor"
        } else {
            "joined"
        };
        coverage.push(json!({"number":number,"status":status,"evidence":evidence}));
        if status != "joined" {
            continue;
        }
        ensure!(node["number"] == number, "response PR number mismatch");
        let reviews = node["reviews"]["nodes"]
            .as_array()
            .context("missing reviews")?;
        let credited: Vec<_> = reviews
            .iter()
            .filter_map(|r| Some((r["author"]["login"].as_str()?, r["state"].as_str()?)))
            .collect();
        let mut pr = json!({"number":number,"oid":node["mergeCommit"]["oid"],"author":node["author"]["login"],"merger":node["mergedBy"]["login"],
            "reviews":credited,"github_evidence":{"source":evidence,"createdAt":node["createdAt"],"mergedAt":node["mergedAt"],
            "reviews":node["reviews"],"closingIssuesReferences":node["closingIssuesReferences"]}});
        if opts.actions {
            pr["github_evidence"]["merge_commit_check_suites"] =
                node["mergeCommit"]["checkSuites"].clone();
        }
        prs.push(pr);
    }
    Ok(
        json!({"main":tip.to_string(),"repository":repo,"pull_requests":prs,"coverage":coverage,"observations":observations,"requests_sent":requests}),
    )
}
