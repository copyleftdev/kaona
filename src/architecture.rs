//! One local A2A request, authorized for exactly two retained Python source payloads.
use crate::store::Store;
use anyhow::{Context, Result, ensure};
use hoa_a2a_server::{Answer, Capabilities, Handler, dispatch};
use hoa_a2a_types::{
    operations::{ErrorCode, Operation},
    wire::A2aObject,
};
use hoa_core::ResourceLimits;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{Read, stdin},
};

const OP: &str = "entropyx.python-public-names.v1";
const REV: &str = "6655b47bbd1147322e6f2483d7f713f64d49b8d5";
const MAX_BYTES: usize = 128 * 1024;

pub struct Investigator {
    pub store: Store,
    pub before: String,
    pub after: String,
}

fn signatures(store: &Store, id: &str) -> Result<Result<BTreeSet<String>, &'static str>> {
    let Some(bytes) = store.bounded_raw(id, MAX_BYTES)? else {
        return Ok(Err("byte_limit"));
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(Err("non_utf8"));
    };
    // Upstream accepts error-recovered trees. Validate syntax and bound its recursive walk.
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&tree_sitter_python::LANGUAGE.into())?;
    let tree = parser
        .parse(text, None)
        .context("Python parser unavailable")?;
    if tree.root_node().has_error() {
        return Ok(Err("syntax_error"));
    }
    let mut cursor = tree.walk();
    loop {
        if cursor.depth() > 128 {
            return Ok(Err("syntax_depth_limit"));
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(
                    entropyx_ast::parse_public_items(text, entropyx_ast::Language::Python)
                        .map(|v| v.into_iter().collect())
                        .ok_or("extractor_failure"),
                );
            }
        }
    }
}

impl Investigator {
    pub(crate) fn compare(&self) -> Result<Value> {
        let before = signatures(&self.store, &self.before)?;
        let after = if self.before == self.after {
            before.clone()
        } else {
            signatures(&self.store, &self.after)?
        };
        let mut result =
            json!({"operation":OP,"entropyx_revision":REV,"before":self.before,"after":self.after});
        match (before, after) {
            (Ok(a), Ok(b)) => {
                let added: Vec<_> = b.difference(&a).collect();
                let removed: Vec<_> = a.difference(&b).collect();
                let details = json!({"added":added,"removed":removed,"before":self.before,"after":self.after,"operation":OP,"entropyx_revision":REV});
                result["status"] = json!("measured");
                result["added_count"] = json!(added.len());
                result["removed_count"] = json!(removed.len());
                result["details_raw_id"] =
                    json!(self.store.put("raw", &serde_json::to_vec(&details)?)?);
            }
            (before, after) => {
                result["status"] = json!("unresolved");
                result["before_reason"] = json!(before.err());
                result["after_reason"] = json!(after.err());
            }
        }
        Ok(result)
    }
}

impl Handler for Investigator {
    async fn handle(&self, op: &'static Operation, params: A2aObject) -> Result<Answer, ErrorCode> {
        if op.rpc != "SendMessage" {
            return Err(ErrorCode::UnsupportedOperation);
        }
        let params: Value =
            serde_json::from_slice(&params.encode()).map_err(|_| ErrorCode::InvalidParams)?;
        let msg = &params["message"];
        let expected = json!({"operation":OP,"before":self.before,"after":self.after});
        if msg["role"] != "ROLE_USER"
            || msg["parts"].as_array().map(Vec::len) != Some(1)
            || msg["parts"][0]["data"] != expected
        {
            return Err(ErrorCode::InvalidParams);
        }
        let data = self.compare().map_err(|e| {
            eprintln!("Architecture measurement failed: {e:#}");
            ErrorCode::Internal
        })?;
        let id = crate::store::digest(
            "architecture-response",
            &serde_json::to_vec(&data).map_err(|_| ErrorCode::Internal)?,
        );
        let mut message = json!({"messageId":id,"role":"ROLE_AGENT","parts":[{"data":data}]});
        if let Some(context) = msg["contextId"].as_str() {
            message["contextId"] = json!(context);
        }
        A2aObject::decode(
            "SendMessageResponse",
            &serde_json::to_vec(&json!({"message":message})).map_err(|_| ErrorCode::Internal)?,
            ResourceLimits::JEV_REQUEST,
        )
        .map(Answer::Object)
        .map_err(|_| ErrorCode::Internal)
    }
}

pub fn serve(agent: Investigator) -> Result<Value> {
    let mut bytes = Vec::new();
    stdin().lock().take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "A2A request exceeds 8 KiB");
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let response = runtime.block_on(dispatch(
        &agent,
        Capabilities::default(),
        Some("1.0"),
        &bytes,
        ResourceLimits::JEV_REQUEST,
    ));
    Ok(serde_json::from_slice(
        response
            .body
            .whole()
            .context("unexpected streaming response")?,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_inputs_cannot_be_reported_as_no_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store(dir.path().into());
        let good = store.put("raw", b"def existing(): pass\n").unwrap();
        for (bytes, reason) in [
            (vec![b' '; MAX_BYTES + 1], "byte_limit"),
            (vec![0xff], "non_utf8"),
            (b"def (:\n".to_vec(), "syntax_error"),
        ] {
            let after = store.put("raw", &bytes).unwrap();
            let agent = Investigator {
                store: Store(dir.path().into()),
                before: good.clone(),
                after,
            };
            let result = agent.compare().unwrap();
            assert_eq!(result["status"], "unresolved");
            assert_eq!(result["after_reason"], reason);
            assert!(result.get("removed_count").is_none());
        }
    }
}
