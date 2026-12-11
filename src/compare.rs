//! Host for the bounded local WhatTheDiff JSON worker (protocol v1).
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use serde::Deserializer;
use serde::de::{MapAccess, Visitor};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fmt, fs,
    io::{Read, Write},
    path::Path,
    process::{ChildStdin, ChildStdout, Command, Stdio},
};

const MAX_INPUT: usize = 65536;
const MAX_REPLY: usize = 4 * 1024 * 1024;
const MAX_FIELDS: usize = 256;
struct FlatObject;

impl<'de> Visitor<'de> for FlatObject {
    type Value = Option<&'static str>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a flat JSON object")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut keys = BTreeSet::new();
        let mut reason = None;
        while let Some((key, value)) = map.next_entry::<String, Value>()? {
            if keys.len() >= MAX_FIELDS {
                reason = Some("field_limit");
            } else if !keys.insert(key) {
                reason = Some("duplicate_key");
            }
            if value.is_array() || value.is_object() {
                reason = Some("non_scalar_value");
            }
        }
        Ok(reason)
    }
}

fn unsupported(bytes: &[u8]) -> Option<&'static str> {
    let mut parser = serde_json::Deserializer::from_slice(bytes);
    match parser.deserialize_map(FlatObject) {
        Ok(reason) if parser.end().is_ok() => reason,
        _ => Some("invalid_or_non_object_json"),
    }
}

fn exchange(
    input: &mut ChildStdin,
    output: &mut ChildStdout,
    sources: &[Vec<u8>],
) -> Result<Vec<u8>> {
    input.write_all(&u32::try_from(sources.len())?.to_be_bytes())?;
    for bytes in sources {
        input.write_all(&u32::try_from(bytes.len())?.to_be_bytes())?;
        input.write_all(bytes)?;
    }
    input.flush()?;
    let mut length = [0; 4];
    output
        .read_exact(&mut length)
        .context("worker ended before reporting coverage")?;
    let n = u32::from_be_bytes(length) as usize;
    ensure!((1..=MAX_REPLY).contains(&n), "invalid worker reply length");
    let mut bytes = vec![0; n];
    output.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Validate upstream identities and occurrence references before sealing a report.
fn counts(report: &Value, inputs: usize) -> Result<(usize, usize)> {
    ensure!(
        report["artifacts"].as_u64() == Some(inputs as u64),
        "worker coverage mismatch"
    );
    let items = report["primitives"]
        .as_array()
        .context("missing primitives")?;
    let mut seen = BTreeSet::new();
    let mut universal = 0;
    for item in items {
        let canonical = item["canonical"]
            .as_str()
            .context("missing canonical value")?;
        let mut hash = blake3::Hasher::new();
        hash.update(b"kv\0");
        hash.update(canonical.as_bytes());
        let identity = hash.finalize();
        ensure!(
            item["identity"].as_str() == Some(identity.to_hex().as_str())
                && seen.insert(*identity.as_bytes()),
            "invalid primitive identity"
        );
        let mut sources = BTreeSet::new();
        let locations = item["occurrences"]
            .as_array()
            .context("missing occurrences")?;
        ensure!(!locations.is_empty(), "empty occurrence list");
        for location in locations {
            let slot = location["artifact"]
                .as_u64()
                .context("missing artifact index")?;
            ensure!(
                slot < inputs as u64 && location["line"].as_u64().is_some(),
                "invalid occurrence"
            );
            sources.insert(slot);
        }
        universal += usize::from(sources.len() == inputs);
    }
    Ok((items.len(), universal))
}

fn compare_batch(
    store: &Store,
    batch: &str,
    input: &mut ChildStdin,
    output: &mut ChildStdout,
) -> Result<Value> {
    let ids: Vec<_> = batch.split(',').collect();
    ensure!(
        (2..=16).contains(&ids.len()),
        "each batch needs 2–16 ordered payload IDs"
    );
    let mut dispositions = Vec::new();
    let mut sources = Vec::new();
    for id in &ids {
        let bytes = store.bounded_raw(id, MAX_INPUT)?;
        let reason = match bytes {
            Some(bytes) => {
                let reason = unsupported(&bytes);
                if reason.is_none() {
                    sources.push(bytes);
                }
                reason
            }
            None => Some("byte_limit"),
        };
        dispositions.push(json!({"payload":id,"reason":reason}));
    }
    if ids.len() != sources.len() {
        return Ok(json!({"status":"unresolved","inputs":dispositions}));
    }
    let bytes = exchange(input, output, &sources)?;
    let report: Value = serde_json::from_slice(&bytes)?;
    let (distinct, universal) = counts(&report, ids.len())?;
    let record = store.put("raw", &bytes)?;
    Ok(
        json!({"status":"measured","inputs":dispositions,"distinct_primitives":distinct,"universal_primitives":universal,"report_raw_id":record}),
    )
}

pub fn run(store: &Store, worker: &Path, batches: &[String]) -> Result<Value> {
    ensure!((1..=32).contains(&batches.len()), "expected 1–32 batches");
    let exe = worker
        .canonicalize()
        .context("resolve WhatTheDiff worker")?;
    let mut binary = Vec::new();
    fs::File::open(&exe)?
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut binary)?;
    ensure!(
        binary.len() <= 64 * 1024 * 1024,
        "worker executable exceeds build retention limit"
    );
    let build = store.put("raw", &binary)?;
    drop(binary);
    let private = tempfile::tempdir()?;
    // Fixed operator-owned executable and arguments. No shell or repository-controlled paths.
    let mut child = Command::new("/usr/bin/timeout")
        .args([
            "--kill-after=1",
            "30",
            "/usr/bin/prlimit",
            "--as=536870912",
            "--cpu=25",
            "--",
        ])
        .arg(&exe)
        .env_clear()
        .current_dir(private.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<Vec<Value>> {
        let mut input = child.stdin.take().context("missing worker input")?;
        let mut output = child.stdout.take().context("missing worker output")?;
        let mut results = Vec::with_capacity(batches.len());
        for batch in batches {
            results.push(compare_batch(store, batch, &mut input, &mut output)?);
        }
        input.write_all(&0u32.to_be_bytes())?;
        Ok(results)
    })();
    let status = child.wait()?;
    let results = result?;
    ensure!(status.success(), "WhatTheDiff worker failed: {status}");
    let receipt = json!({"operation":"wtd.flat-json.v1","worker_build":build,"batches":results});
    Ok(json!({"receipt_raw_id":store.put("raw",&serde_json::to_vec(&receipt)?)?,"result":receipt}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalization_cannot_hide_order_or_duplicates() {
        assert_eq!(unsupported(br#"{"steps":[1,2]}"#), Some("non_scalar_value"));
        assert_eq!(unsupported(br#"{"a":1,"a":2}"#), Some("duplicate_key"));
        assert_eq!(
            unsupported(br#"{"a":1} trailing"#),
            Some("invalid_or_non_object_json")
        );
        assert_eq!(unsupported(br#"{"b":true,"a":1}"#), None);
    }
}
