# Repository history corpus

Each case walks every parent reachable from one pinned commit in a bare repository. For the selected path, the oracle reads raw Git tree objects and compares the ordered facts across all parent edges, including root introductions. The manifest freezes full commit IDs, path names, expected counts and fact digests. Dates and daily counts use UTC committer timestamps. Imported history can concentrate many older changes on one day. [Manifest](manifest.json)

| Repository | Committer years | Commits | Merges | Peak commits/day | Path | Path changes |
|---|---|---:|---:|---:|---|---:|
| curl | 1999–2002 | 2,785 | 0 | 38 | lib/url.c | 233 |
| zlib | 2011–2024 | 635 | 0 | 59 | zlib.h | 172 |
| EntropyX | 2026 | 28 | 0 | 27 | Cargo.toml | 8 |
| uv | 2023–2024 | 1,605 | 0 | 40 | Cargo.toml | 175 |
| Git | 2005 | 2,269 | 117 | 35 | Makefile | 399 |

The Git case includes three roots and a five-parent merge. The Makefile in tree 406548bda4dfb72566db6e515e38604a7641ec15 stores mode 100664. Native Git displays 100644 in ls-tree. Reading the tree bytes directly preserves this early metadata in both the oracle and the evidence contract. The separate Flask case exercises all captured refs. [Flask baseline and procedure](../../docs/test-plan.md#pinned-flask-differential)

## Reproduce

Run from the Kaona project root with Git, Python 3, Cargo and jq. The first run downloads the selected histories. Subsequent runs reuse the cache.

```sh
cargo build --release --locked
kaona_bin="$(cargo metadata --no-deps --format-version 1 | jq -r .target_directory)/release/kaona"
cache_dir="$(mktemp -d)"
python3 tests/corpus/run.py "$cache_dir" "$kaona_bin"
```

## Compare retained JSON with WhatTheDiff

The local worker uses Zig 0.14.0 and upstream revision dc45dbe4220c9bf0cdadbb4e94093f9b99839375. The host uses Linux timeout and prlimit. Each batch accepts 2–16 ordered evidence payload IDs. Each input can contain up to 64 KiB and 256 unique scalar fields in one flat JSON object. An unsupported input makes the whole batch unresolved and its disposition records the reason. The receipt references retained comparison reports. Upstream canonical values represent scalar text, so matching primitives alone cannot establish JSON type equality.

```sh
git clone --bare https://github.com/copyleftdev/whatthediff.git "$cache_dir/wtd.git"
workers/wtd/build.sh "$cache_dir/wtd.git" "$cache_dir/wtd-worker"
python3 tests/corpus/wtd_uv.py "$cache_dir" "$kaona_bin" "$cache_dir/wtd-worker"
```

The uv fixture resolves the before/after Git blob IDs through the snapshot inventory and supplies their payload IDs to kaona compare-json. The badge message changed from Puffin to uv. Five other key/value primitives persisted. The test checks every primitive and input occurrence against independently parsed JSON, compares the new blob to itself, and passes a Cargo.toml blob to verify unresolved coverage. This exercises a bounded local worker. Distributed scheduling, large-population clustering and performance gates remain open. [Historical commit](https://github.com/astral-sh/uv/commit/2586f655bbf650a9797c8f88b6d9066eefe7a3dc)
