use crate::{Store, oid, string};
use anyhow::{Context, Result, ensure};
use git2::{ObjectType, Oid};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

/// Supply one numeric record per commit. Only Kaona-generated counts reach the tool.
pub fn parent_counts(store: &Store, snapshot: &str, executable: &Path) -> Result<Value> {
    let snap = store.body("snapshot", snapshot)?;
    let inventory = store.body("inventory", string(&snap["inventory"])?)?;
    let mut rows = Vec::new();
    let mut members = Vec::new();
    for entry in inventory["entries"]
        .as_array()
        .context("missing inventory")?
    {
        if entry["type"] != "commit" {
            continue;
        }
        let payload = string(&entry["payload"])?;
        let raw = store.get("raw", payload)?;
        ensure!(
            Oid::hash_object(ObjectType::Commit, &raw)? == oid(&entry["oid"])?,
            "commit mismatch"
        );
        let count = raw
            .split(|&b| b == b'\n')
            .take_while(|line| !line.is_empty())
            .filter(|line| line.starts_with(b"parent "))
            .count();
        rows.push(json!({"parents":count}));
        members.push(payload.to_owned());
    }
    ensure!(!rows.is_empty(), "empty commit population");
    members.sort();
    let roots: Vec<_> = crate::snapshot_targets(&snap)?
        .into_iter()
        .map(crate::tagged)
        .collect();
    let scope = store.record(
        "scope",
        json!({"roots":roots,"path_prefixes_hex":[],"evidence":[]}),
    )?;
    let population = store.record("population",json!({"unit":"commit","scope":scope,"members":members,"selection":"all commits in the selected root closure"}))?;
    let tool = executable
        .canonicalize()
        .context("resolve operator-supplied Vajra executable")?;
    let build = store.put("raw", &fs::read(&tool)?)?;
    let temp = tempfile::tempdir()?;
    let input = serde_json::to_vec(&rows)?;
    fs::write(temp.path().join("input.json"), &input)?;
    let args = ["stats", "input.json", "--format", "json", "--quiet"];
    let invoke = |args: &[&str]| -> Result<Vec<u8>> {
        let out = Command::new(&tool)
            .args(args)
            .env_clear()
            .current_dir(temp.path())
            .output()?;
        ensure!(
            out.status.success(),
            "Vajra failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(out.stdout)
    };
    let version = String::from_utf8(invoke(&["--version"])?)?;
    let bytes = invoke(&args)?;
    let stats: Value = serde_json::from_slice(&bytes)?;
    let metrics = stats["paths"]
        .as_array()
        .context("missing Vajra stats paths")?
        .iter()
        .find(|item| item["path"] == "$[*].parents")
        .context("missing parent-count statistics")?;
    ensure!(
        metrics["total_count"].as_u64() == Some(rows.len() as u64),
        "Vajra population mismatch"
    );
    let mean = metrics["numeric"]["mean"]
        .as_f64()
        .context("missing mean")?;
    let config = store.put("raw", &serde_json::to_vec(&args)?)?;
    let tool = json!({"name":"vajra","version":version.trim(),"build":build,"config":config});
    let input_id = store.put("raw", &input)?;
    let coverage = json!({"stage":"measure","scope":"selected commit closure","unit":"commit","eligible":rows.len(),"examined":rows.len(),"failed":0,"skipped":[],"unknown":[]});
    let fact = json!({"kind":"measurement","metrics":[{"name":"mean_parent_count","unit":"parents_per_commit","value":mean.to_string()}],"population":population});
    let output = store.record("instrumentOutput",json!({"tool":tool,"operation":"commit-parent-stats.v1","items":[{"input":input_id,"status":"examined","reason":null,"facts":[fact]}],"coverage":[coverage]}))?;
    let raw_output = store.put("raw", &bytes)?;
    let evidence = store.record("evidence",json!({"snapshot":snapshot,"state":"derived","fact":fact,"objects":[],"dependencies":[],"tool":tool,"inputs":[input_id,population,raw_output],"output":output}))?;
    Ok(
        json!({"evidence":evidence,"population":population,"tool":tool,"commits":rows.len(),"mean_parent_count":mean,"raw_response":raw_output,"instrument_output":output}),
    )
}
