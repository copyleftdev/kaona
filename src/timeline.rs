//! First-parent integration events, with optional joins to retained PR observations.
use crate::{Store, oid, restore, tagged};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Datelike, NaiveDate};
use git2::Repository;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs::File, io::Read, path::PathBuf};

#[derive(clap::Args)]
pub struct Options {
    #[arg(long)]
    pub(crate) store: PathBuf,
    #[arg(long)]
    pub(crate) snapshot: String,
    /// Captured root name (use HEAD for a default single-revision capture).
    #[arg(long, default_value = "HEAD")]
    pub(crate) reference: String,
    /// First UTC committer date to include (YYYY-MM-DD).
    #[arg(long)]
    pub(crate) since: Option<NaiveDate>,
    /// Last UTC committer date to include (YYYY-MM-DD).
    #[arg(long)]
    pub(crate) until: Option<NaiveDate>,
    #[arg(long, default_value_t = 1_000_000)]
    pub(crate) max_commits: usize,
    /// Walk every parent and report Git author/committer attribution, including non-merges.
    #[arg(long, conflicts_with_all = ["pr_records", "pr_records_id"])]
    pub(crate) attribution: bool,
    /// Optional offline PR observations in the Fabric study format, pinned to this tip.
    #[arg(long)]
    pub(crate) pr_records: Option<PathBuf>,
    /// Replay retained PR observations by raw member ID.
    #[arg(long, conflicts_with = "pr_records")]
    pub(crate) pr_records_id: Option<String>,
}

#[derive(Deserialize)]
struct Observations {
    main: String,
    pull_requests: Vec<PullRequest>,
}
#[derive(Deserialize)]
struct PullRequest {
    number: u64,
    oid: String,
    author: String,
    merger: String,
    reviews: Vec<(String, String)>,
    github_evidence: Option<Value>,
}

type Evidence = BTreeMap<(String, String), (usize, PullRequest)>;

fn load_records(
    opts: &Options,
    store: &Store,
    tip: git2::Oid,
) -> Result<(Option<String>, Evidence)> {
    const MAX: usize = 8 * 1024 * 1024;
    let bytes = if let Some(id) = &opts.pr_records_id {
        store
            .bounded_raw(id, MAX)?
            .context("PR observations exceed 8 MiB")?
    } else if let Some(path) = &opts.pr_records {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX, "PR observations exceed 8 MiB");
        bytes
    } else {
        return Ok((None, Evidence::new()));
    };
    let observations: Observations = serde_json::from_slice(&bytes)?;
    ensure!(
        observations.main == tip.to_string(),
        "PR observations cover another tip"
    );
    let mut records = Evidence::new();
    for (i, pr) in observations.pull_requests.into_iter().enumerate() {
        ensure!(
            pr.number > 0 && pr.oid == git2::Oid::from_str(&pr.oid)?.to_string(),
            "invalid PR reference"
        );
        let key = (pr.oid.clone(), pr.number.to_string());
        ensure!(
            records.insert(key, (i, pr)).is_none(),
            "duplicate PR observation"
        );
    }
    Ok((Some(store.put("raw", &bytes)?), records))
}

fn pr_number(subject: &[u8]) -> Option<&str> {
    let suffix = subject.strip_prefix(b"Merge pull request #")?;
    let end = suffix.iter().position(|b| !b.is_ascii_digit())?;
    if end == 0 || !suffix[end..].starts_with(b" from ") {
        return None;
    }
    std::str::from_utf8(&suffix[..end]).ok()
}

/// Preserve sign-off order and a fingerprint of the parsed trailer value.
fn signoffs(message: &[u8]) -> Result<Vec<Value>> {
    let trailers = git2::message_trailers_bytes(message)?;
    let mut result = Vec::new();
    for (key, value) in trailers.iter() {
        if !key.eq_ignore_ascii_case(b"Signed-off-by") {
            continue;
        }
        let value = value.trim_ascii();
        let name = value.iter().rposition(|b| *b == b'<').and_then(|i| {
            let name = value[..i].trim_ascii();
            let email = value[i + 1..].strip_suffix(b">")?;
            (!name.is_empty()
                && !email.is_empty()
                && !name.contains(&b'<')
                && !email.contains(&b'>'))
            .then_some(name)
        });
        use sha2::{Digest, Sha256};
        result.push(json!({"name_hex":name.map(hex::encode),"value_sha256":hex::encode(Sha256::digest(value))}));
    }
    Ok(result)
}

/// All-parent walk: the revwalk deduplicates shared ancestors. Display names are
/// metadata; retaining exact bytes avoids merging identities via lossy decoding.
fn attribution(opts: &Options, repo: &Repository, tip: git2::Oid) -> Result<Value> {
    let walk = crate::commit_walk(repo, [tip].into_iter().collect())?;
    let mut examined = 0;
    let mut different = 0;
    let mut signoff_count = 0usize;
    let mut unresolved = 0usize;
    let mut with_signoffs = 0usize;
    let mut pairs = BTreeMap::new();
    let mut events = Vec::new();
    for id in walk {
        ensure!(
            examined < opts.max_commits,
            "ancestry exceeds --max-commits"
        );
        let commit = repo.find_commit(id?)?;
        examined += 1;
        let timestamp = commit.time().seconds();
        let day = DateTime::from_timestamp(timestamp, 0)
            .context("invalid committer timestamp")?
            .date_naive();
        if opts.since.is_some_and(|d| day < d) || opts.until.is_some_and(|d| day > d) {
            continue;
        }
        let author = commit.author();
        let committer = commit.committer();
        let a = author.name_bytes();
        let c = committer.name_bytes();
        different += usize::from(a != c);
        let signers = signoffs(commit.message_bytes())?;
        signoff_count += signers.len();
        unresolved += signers.iter().filter(|s| s["name_hex"].is_null()).count();
        with_signoffs += usize::from(!signers.is_empty());
        *pairs.entry((a.to_vec(), c.to_vec())).or_insert(0usize) += 1;
        events.push((
            timestamp,
            commit.id(),
            json!({"commit":tagged(commit.id()),"committer_unix":timestamp,
            "author_name_hex":hex::encode(a),"committer_name_hex":hex::encode(c),"signed_off_by":signers}),
        ));
    }
    events.sort_unstable_by_key(|(t, id, _)| (*t, *id));
    let totals:Vec<_> = pairs.into_iter().map(|((a,c),count)| json!({
        "author_name":std::str::from_utf8(&a).ok(),"author_name_hex":hex::encode(&a),
        "committer_name":std::str::from_utf8(&c).ok(),"committer_name_hex":hex::encode(&c),"count":count
    })).collect();
    Ok(
        json!({"algorithm":"kilo.git-attribution.v2","snapshot":opts.snapshot,"reference":opts.reference,
        "tip":tagged(tip),"since":opts.since.map(|d|d.to_string()),"until":opts.until.map(|d|d.to_string()),
        "reachable_commits_examined":examined,"commits_in_window":events.len(),"different_names":different,
        "signoff_occurrences":signoff_count,"commits_with_signoffs":with_signoffs,"unresolved_signoff_names":unresolved,
        "pairs":totals,"events":events.into_iter().map(|(_,_,e)|e).collect::<Vec<_>>()}),
    )
}

pub fn local_attribution(store: PathBuf, snapshot: String, reference: String) -> Result<Value> {
    run(Options {
        store,
        snapshot,
        reference,
        since: None,
        until: None,
        max_commits: 1_000_000,
        attribution: true,
        pr_records: None,
        pr_records_id: None,
    })
}

pub fn run(opts: Options) -> Result<Value> {
    if let (Some(start), Some(end)) = (opts.since, opts.until) {
        ensure!(start <= end, "--since must precede or equal --until");
    }
    let store = Store(opts.store.clone());
    let snapshot = store.body("snapshot", &opts.snapshot)?;
    let name = hex::encode(&opts.reference);
    let target = snapshot["roots"]
        .as_array()
        .context("missing roots")?
        .iter()
        .find(|r| r["name_hex"] == name)
        .context("ref absent from capture")?;
    let temp = tempfile::tempdir()?;
    let repo = Repository::init_bare(temp.path())?;
    restore(&store, &opts.snapshot, &repo)?;
    let tip = repo
        .find_object(oid(&target["target"])?, None)?
        .peel_to_commit()?
        .id();
    if opts.attribution {
        return attribution(&opts, &repo, tip);
    }
    let (source, records) = load_records(&opts, &store, tip)?;
    let mut next = Some(tip);
    let mut walked = 0;
    let mut events = Vec::new();
    let mut years = BTreeMap::<(i32, Vec<u8>), usize>::new();
    let mut matched = 0;
    let mut joined = 0;
    while let Some(id) = next {
        ensure!(
            walked < opts.max_commits,
            "first-parent walk exceeds --max-commits"
        );
        let commit = repo.find_commit(id)?;
        walked += 1;
        next = commit.parent_ids().next();
        if commit.parent_count() < 2 {
            continue;
        }
        let timestamp = commit.time().seconds();
        let day = DateTime::from_timestamp(timestamp, 0)
            .context("invalid committer timestamp")?
            .date_naive();
        if opts.since.is_some_and(|d| day < d) || opts.until.is_some_and(|d| day > d) {
            continue;
        }
        let author = commit.author();
        let number = pr_number(commit.summary_bytes().unwrap_or_default());
        let mut event = json!({"commit":tagged(id),"committer_unix":timestamp,"author_name_hex":hex::encode(author.name_bytes()),"pr_number_text":number});
        if let Some(n) = number {
            matched += 1;
            *years
                .entry((day.year(), author.name_bytes().to_vec()))
                .or_default() += 1;
            if let Some((index, obs)) = records.get(&(id.to_string(), n.to_owned())) {
                event["pr_observation"] = json!({"raw":source,"pointer":format!("/pull_requests/{index}"),"author":obs.author,"merger":obs.merger,"reviews":obs.reviews});
                if let Some(evidence) = &obs.github_evidence {
                    event["pr_observation"]["github_evidence"] = evidence.clone();
                }
                joined += 1;
            }
        } else {
            event["excluded_reason"] = json!("nonstandard_merge_subject");
        }
        events.push(event);
    }
    let totals:Vec<_> = years.into_iter().map(|((year,name),count)|json!({"year":year,"author_name":std::str::from_utf8(&name).ok(),"author_name_hex":hex::encode(&name),"count":count})).collect();
    Ok(
        json!({"algorithm":"kilo.developer-timeline.v1","snapshot":opts.snapshot,"reference":opts.reference,
        "tip":tagged(tip),"since":opts.since.map(|d| d.to_string()),"until":opts.until.map(|d|d.to_string()),
        "first_parent_commits_examined":walked,"merges_in_window":events.len(),"matched":matched,
        "coverage_note":if matched==0 {"No matching PR merge subjects in this window. Use --attribution to inspect recorded roles across all reachable commits."} else {"Counts cover matching first-parent merges. Use --attribution for author and committer roles across the full ancestry."},
        "excluded":events.len()-matched,"pr_records_raw":source,"joined_prs":joined,"yearly":totals,"events":events}),
    )
}

#[cfg(test)]
mod tests {
    use super::signoffs;

    #[test]
    fn signoff_scope_order_and_unresolved_values() {
        let message = b"subject\n\nSigned-off-by: Example in prose <a@b>\n\nMore prose.\n\nReviewed-by: Reviewer <r@b>\nsIgNeD-oFf-By: A\xff <a@b>\nSigned-off-by: unknown\nSigned-off-by: A\xff <a@b>\n";
        let entries = signoffs(message).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0]["name_hex"], "41ff");
        assert!(entries[1]["name_hex"].is_null());
        assert_eq!(entries[0], entries[2]);
    }
}
