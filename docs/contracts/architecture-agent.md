# Architecture investigator · Python public-name changes

The Architecture investigator uses the public-item extractor from EntropyX revision `6655b47bbd1147322e6f2483d7f713f64d49b8d5`. The operation answers a bounded question: which function, class and method names did this extractor add or remove between two Python blobs? It can supply evidence for a PR review, a compatibility investigation or a path move. Its output alone cannot establish a package-wide removal, a changed call signature or a runtime behavior change. The Python backend omits module variables and many private names. [Pinned Python extractor](https://github.com/copyleftdev/entropyx/blob/6655b47bbd1147322e6f2483d7f713f64d49b8d5/crates/entropyx-ast/src/python_lang.rs)

Upstream issue 1 records a 19,613-commit cold scan stopped after 6 h 33 min at a reported 3.5 GB peak RSS. The pinned scanner already bounds the default commit walk and interns paths. Its whole-repo workflow still has different costs from a two-blob examination, including blame and co-change aggregation. Kaona loads two selected content members and invokes only the AST library. It never invokes the EntropyX scanner in this operation. [Upstream issue](https://github.com/copyleftdev/entropyx/issues/1) · [Pinned scanner](https://github.com/copyleftdev/entropyx/blob/6655b47bbd1147322e6f2483d7f713f64d49b8d5/crates/entropyx-cli/src/main.rs)

## Calling the agent

The caller selects a reviewed path pair or a specific parent edge from a sealed snapshot. Map the two native Git blob IDs to their inventory payload IDs. Retain the snapshot, commit/tree IDs, paths and parent ordinal with the calling investigation. The operation also accepts two selected revisions without assuming ancestry. It makes a pairwise measurement and returns its input IDs. The host grants the local one-shot process exactly that pair. Input and output on stdio are one A2A 1.0 JSON-RPC document each, dispatched and validated by HOA. This version has local transport only.

The following inputs come from Flask commit `04994df59f2f642e52ba46ca656088bcdb931262`, its first parent and `src/flask/helpers.py`. Run against a Kaona store that captured this history.

```sh
before=02a9c0501a628475681d39dae83141ed610a189b5b9ee61be5d8e4d30a178002
after=6aedf6610c48f5d10b50f49ccc014adf5959567dd414b26734852d63ecc737ed
jq -n --arg before "$before" --arg after "$after" '{
  jsonrpc:"2.0", id:1, method:"SendMessage", params:{message:{
    messageId:"flask-helpers", role:"ROLE_USER", parts:[{data:{
      operation:"entropyx.python-public-names.v1", before:$before, after:$after
    }}]
  }}
}' | cargo run --locked --quiet -- architecture --store ./evidence --before "$before" --after "$after"
```

A measured reply contains added and removed counts and the raw content ID of the complete sorted name lists. Resolve the ID in the local store under objects/HH/REST. An unresolved reply supplies a reason per affected side. Each blob is limited to 128 KiB with one sentinel byte read for size detection. Kaona rejects invalid UTF-8, syntax-error trees and trees deeper than 128 before invoking the recursive extractor. The request limit is 8 KiB. Equal payload IDs are parsed once per request. Cross-request parse caching and remote agent discovery are outside this implementation.

## Verification on the pinned Flask snapshot

| Comparison | Result |
|---|---|
| First-parent `src/flask/helpers.py` at `04994df5` | Two removed names, `class:locked_cached_property` and `fn:is_ip`. Zero added. |
| `flask/app.py` in the parent of `ca278a86` to `src/flask/app.py` in that commit | Both paths resolve to the same blob. Zero names added or removed. |

Both measurements ran through HOA's SendMessage dispatcher against retained Kaona payloads. The positive and negative cases exercise one Python module pair at a time. No large-repository throughput result is claimed. [Flask helpers change](https://github.com/pallets/flask/commit/04994df59f2f642e52ba46ca656088bcdb931262) · [Flask layout change](https://github.com/pallets/flask/commit/ca278a8694f42e569a6d9f7d71c669465019bf06)
