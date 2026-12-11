# Portable timeline graph v1

Kaona exports one developer-timeline result per immutable SQLite file. Packing and querying work offline. S3 or Cloudflare R2 can hold a collection of these files without a graph server. Consumers need the object key and an independently obtained SHA-256 receipt. The receipt identifies these exact database bytes. Repacking equivalent facts with different input formatting or a different SQLite build can produce a different object.

## Local use

```sh
kaona graph-pack --timeline enriched-timeline.json --directory graphs > receipt.json
sqlite3 -readonly "$(jq -r .file receipt.json)" \
  "SELECT source_kind, source_key, rel FROM relationships
   WHERE target_kind='pr_number' AND target_key='2353';"
```

The SQLite application ID is 1263094863 and user_version is 1. Nodes deduplicate (kind, key) within the artifact. Edges use integer node references and have indexes in both directions. PR numbers and Git author names are scoped to this graph. An author-name match across repositories requires independent identity evidence. The source row carries snapshot and tip IDs and the complete zlib-compressed input timeline. To resolve an edge citation, use its event ordinal as the zero-based index in the recovered timeline's events array. GitHub evidence pointers there identify upstream observations retained by Kaona. The source repository, raw vault objects and other investigation outputs have their own storage and access policies.

The indexed relationships cover recorded Git merge authors, PR numbers from merge subjects, observed authors, mergers and reviewers, linked closing issues and Actions runs when present. Multiple reviews by the same login yield one reviewer relationship per event. Individual states and observation coverage remain available in the source timeline. Interpret missing edges within that coverage. An agent can use the view to select a small subgraph and then retrieve the corresponding evidence before writing a claim.

## Optional S3 transport

The helper uses Python 3.11+ and boto3 with its normal AWS profile or credential chain. The endpoint is optional for AWS. For R2 use the account endpoint and its configured region. Nothing is published by graph-pack. [Cloudflare R2 endpoint configuration](https://developers.cloudflare.com/r2/examples/aws/aws-cli/)

```sh
id=$(jq -r .sha256 receipt.json)
python3 tools/graph_s3.py push --directory graphs --sha256 "$id" \
  --bucket "$bucket" --endpoint-url "$endpoint"
python3 tools/graph_s3.py pull --directory local-cache --sha256 "$id" \
  --bucket "$bucket" --endpoint-url "$endpoint"
```

The remote key is graphs/v1/HH/SHA256.sqlite.gz, where HH is the first two hex digits of the uncompressed database digest. Push checks that digest and sends one gzip object using PutObject. Pull uses GetObject, decompresses into a private staging file, verifies the digest, and publishes the file atomically. A verified local hit skips the object request. A wrong digest or oversized download leaves no published graph. The current transport supports up to 5,000,000,000 bytes compressed and expanded. The packer accepts timelines up to 128 MiB. Anyone with read access to the graph can recover the input timeline.

## Fabric measurement

For the seven-PR enriched timeline, 729 merge events produced 1,442 nodes and 1,447 edges. The input JSON was 123,113 bytes, the indexed graph 286,720 bytes and the gzip transfer 135,784 bytes. This example pays storage overhead for indexed lookup and exact timeline recovery. A local S3 emulator round trip preserved every byte and a substituted object failed verification. Production endpoint compatibility and large-collection performance remain unmeasured. A collection catalog for discovery by repository or date can reference these digests independently of the object format.

The packer also accepts kilo.git-attribution.v1. Each in-window commit has one authored and one committed edge from a git_name_hex node to that commit. Both edges cite the same event ordinal. Matching the two roles by ordinal retrieves an author–committer pair with its commit evidence. Same-name roles share a node within this graph. This identifier represents raw name bytes and makes no cross-repository identity assertion.

Attribution v2 retains the ordered Signed-off-by occurrences parsed from the Git trailer block. Each occurrence has a SHA-256 of the parsed, ASCII-trimmed trailer value and the hex bytes of the name when the value has a recognizable name and angle-bracket address. A null name preserves an unresolved occurrence. Each distinct resolved name supplies one signed_off_by edge to its commit, citing the event containing all occurrences. Duplicate occurrences remain in that array. These are message claims. Cryptographic signature validation, code review and verification of a person's identity require separate evidence. V1 graphs and inputs remain readable and carry no sign-off coverage.
