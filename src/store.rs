use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};
use tempfile::NamedTempFile;

pub struct Store(pub PathBuf);

pub fn digest(domain: &str, bytes: &[u8]) -> String {
    let mut hash = blake3::Hasher::new();
    hash.update(b"kilo/v1/");
    hash.update(domain.as_bytes());
    hash.update(&[0]);
    hash.update(bytes);
    hash.finalize().to_hex().to_string()
}

impl Store {
    fn path(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
            "invalid content ID"
        );
        Ok(self.0.join("objects").join(&id[..2]).join(&id[2..]))
    }

    pub fn put(&self, domain: &str, bytes: &[u8]) -> Result<String> {
        let id = digest(domain, bytes);
        let path = self.path(&id)?;
        if !path.exists() {
            let dir = path.parent().unwrap();
            fs::create_dir_all(dir)?;
            let mut temp = NamedTempFile::new_in(dir)?;
            temp.write_all(bytes)?;
            match temp.persist_noclobber(&path) {
                Ok(_) => return Ok(id),
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.get(domain, &id)?;
        Ok(id)
    }

    /// Return None when a payload exceeds the caller's read budget.
    pub fn bounded_raw(&self, id: &str, limit: usize) -> Result<Option<Vec<u8>>> {
        let mut bytes = Vec::new();
        fs::File::open(self.path(id)?)
            .with_context(|| format!("missing raw member {id}"))?
            .take(limit as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Ok(None);
        }
        ensure!(
            digest("raw", &bytes) == id,
            "integrity failure in raw member {id}"
        );
        Ok(Some(bytes))
    }

    pub fn get(&self, domain: &str, id: &str) -> Result<Vec<u8>> {
        let bytes =
            fs::read(self.path(id)?).with_context(|| format!("missing {domain} member {id}"))?;
        ensure!(
            digest(domain, &bytes) == id,
            "integrity failure in {domain} member {id}"
        );
        Ok(bytes)
    }

    pub fn record(&self, domain: &str, body: Value) -> Result<String> {
        let envelope = json!({"body":body,"domain":domain,"version":1});
        self.put(domain, &serde_json::to_vec(&envelope)?)
    }

    pub fn body(&self, domain: &str, id: &str) -> Result<Value> {
        let v: Value = serde_json::from_slice(&self.get(domain, id)?)?;
        ensure!(
            v["domain"] == domain && v["version"] == 1,
            "invalid {domain} envelope"
        );
        Ok(v["body"].clone())
    }
}
