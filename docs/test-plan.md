# Kaona test plan

The immediate release decision is whether an indexed query can replace the current full replay for interactive reads. Correctness, integrity and performance have separate gates. Run small repository tests on code changes. Run the pinned Flask differential before changing the traversal, evidence format or query backend. The broader [milestone gates](engineering-specification.md#9-verification-and-delivery-gates) cover later releases.

## Checks exercised on the current implementation

| Scope | Oracle and acceptance condition | Reproduction |
|---|---|---|
| Merge-parent attribution and offline integrity | Native-Git golden fixture. After the source is removed, replay reproduces the same result, attributes the deletion to the correct parent and rejects a wrong digest, corrupted member or missing member. | `cargo test --locked sealed_history` |
| Ref traversal | Generated disconnected and shared histories, annotated and nested tags, a tag targeting a blob, and detached HEAD. Capture retains the expected objects and replay counts unique commits. | `cargo test --locked all_refs` |
| Architecture investigator | Invalid UTF-8, syntax errors and over-budget input yield an unresolved result. Two Flask A2A examples distinguish a real public-name removal from an identical-blob move. | `cargo test --locked partial_inputs` and [agent fixture](contracts/architecture-agent.md) |
| Review narrative | Recorded Jev classifications plus three controlled histories distinguish an assertion added after review, one already present and one dropped at integration. Replay must reproduce the checked-in result. | `python3 examples/review-proof/prove.py > actual.json && diff examples/review-proof/result.json actual.json` |
| Real review evidence | Six retained calls agree with the six preassigned passage labels on both questions. Compare reviewed and merged code for the requested expression. This checks transcript interpretation on the selected examples. | [Flask review verifier and inputs](../examples/review-proof/flask/README.md) |
| Cleanup reliability | Two branches share identical before/after blobs and different commit messages. Invoke only the matched, locally authored implementations. Check callback order and error propagation with no failure and failures at positions 1, 2 and 3. | `python3 examples/cleanup-proof/prove.py > actual.json && diff examples/cleanup-proof/result.json actual.json` |
| Full Flask path history | Independently reconstruct facts using native Git over the pinned roots. Require exact ordered equality for every fact and absence of extra facts. | Procedure below |

## Cleanup regression

The fixture's contract is to attempt all three cleanups and report any injected error. In both synthetic histories, the original and changed implementations produce the same result on the happy path and both propagate an error on every failure case. Compare the actual callback sequence as well:

| Callback that raises | Expected attempts | Attempts after the change |
|---|---|---|
| None | 1, 2, 3 | 1, 2, 3 |
| First | 1, 2, 3 | 1 |
| Middle | 1, 2, 3 | 1, 2 |
| Last | 1, 2, 3 | 1, 2, 3 |

The two branches have different commit messages and identical before/after blobs. After source removal, the harness replays the path, matches retained bytes to locally authored fixture functions, and executes those functions. Both branches must reproduce the table. [Harness](../examples/cleanup-proof/prove.py) · [Recorded results](../examples/cleanup-proof/result.json)

The Flask comparison provides separate static evidence. Given excerpts from the parent and fixed revisions, Jev predicted that app-context teardown would stop and continue, respectively, after the first callback raised. It returned unknown for author motive in both calls. The historical test checks four callback and signal invocations. That test was inspected; the execution results above belong to the synthetic fixture. [Recorded Jev calls](../examples/cleanup-proof/flask-calls.json) · [Historical change and test](https://github.com/pallets/flask/commit/fbb6f0bc4c60a0bada0e03c3480d0ccf30a3c1df)

## Pinned Flask differential

Use a local bare clone whose refs match [flask-baseline.refs](contracts/flask-baseline.refs), including HEAD pointing to main. The oracle reads the listed OIDs directly. It walks parent links with native Git, looks up the selected path in each distinct tree and compares its mode and OID on every parent edge, including a comparison with the empty tree for the root. It does not call Kaona to determine its expected answer.

```sh
repo=/path/to/pinned/flask.git
git -C "$repo" for-each-ref --format='%(refname) %(objectname)' | diff docs/contracts/flask-baseline.refs -
cargo run --locked -- investigate "$repo" --all-refs --store ./evidence > capture.json
snapshot=$(jq -r .snapshot capture.json)
cargo run --locked -- replay --store ./evidence --snapshot "$snapshot" --path src/flask/app.py > replay.json
python3 tests/flask_history.py "$repo" replay.json
```

Verified population: 5,607 commits, 7,344 parent edges and 369 changes to the selected path. The independently reconstructed fact-list SHA-256 is `43dcd752d0215f4cacd0379d7f30df2210889c00c416f42de67d48d0f2810b11`. This digest excludes the capture ID, so it can be compared across acquisitions of the same roots. Kaona's replay digest includes the snapshot ID. For repeated reads of the same capture, pass the original replay digest with `--expect`.

Negative control: copy replay.json, change second-parent ordinals from 1 to 0 and leave all 369 facts present. The verifier must exit nonzero. A count-only check would pass this altered output.

## Persistent index verification

The `indexed_reads_match_replay_across_merge_modes_and_failed_publication` integration test exercises a three-parent merge, a non-UTF-8 name on Unix, an executable-bit change with identical bytes, a directory becoming a file and an absent path. It exhausts the builder budget at every change position in that fixture, checks that the previous generation remains readable and verifies that an oversized query emits no partial answer.

On the pinned Flask snapshot, the release builder indexed 51,544 changed path/parent-edge pairs in 4.27 s with 56,348 KiB peak RSS. The filesystem was tmpfs and the page cache was not flushed. The 369-fact indexed answer matched full replay byte-for-byte and passed the native Git differential. A Linux syscall trace showed writes only to stdout during the query. Killing a replacement builder after staging began left the previously published answer readable.

Warm release CLI measurement: AMD Ryzen Threadripper PRO 5975WX, one process at a time, one warmup, 50 fresh CLI invocations of `history` on `src/flask/app.py`, 292,653 output bytes per invocation, stdout sent to /dev/null. Median 6.30 ms and nearest-rank p95 7.59 ms. This measures process startup, SQLite lookup, evidence reconstruction, digesting and serialization for one query class. It does not establish disk-cold, concurrent or million-commit performance.

## Gates still open

| Gate | Required experiment and pass condition |
|---|---|
| Unprompted reliability detection | Give the detector held-out histories with planted failure-path regressions and benign error-handling changes. Withhold the affected paths and triggers. Score detection, false alarms and unresolved cases separately. The cleanup fixture exercises a known trigger. |
| Incremental indexing and crash recovery | Add, move and delete refs, interrupt indexing at each publication boundary, resume with duplicate work, and compare against a clean full build. Every published generation must be readable, internally consistent and scoped to its own roots. |
| Warm-query performance | Instrument object writes. Require zero rewrites on an index hit. Benchmark release-build cold construction, incremental extension and warm queries separately. Record hardware, storage, concurrency, result size, repetitions, percentile distribution and peak memory. The proposed p95 target is under 10 ms for declared warm query classes. |
| Scale | Generate the specified million-commit corpus with known topology, measure throughput and memory, and retain a result digest for parity checks across worker counts. |
| Deeper maintenance story | Plant an original fix, backport with a different OID, similar unrelated patch and tagged releases on separate branches. Require correct branch-specific inclusion, citations and uncertainty for ambiguous matches. A public case requires independent inspection of the landed trees and release metadata. |

The incremental index regression covers a forced branch replacement, removal of a side branch, a new ref, and a fast-forward over an unchanged tree. After deleting the source, it checks the reuse count, compares three paths with full replay and clean rebuild, exhausts the publication budget and retries. On the pinned curl corpus, a SIGKILL during an incremental transaction preserved the published path answer byte-for-byte. Retrying reused all 2,785 commits and returned the same answer. Incremental acquisition and interruption at every filesystem boundary remain open.

The release-tracing regression seals four annotated tags, deletes the source and traces a known single-path change. The expected cases are original commit present, identical path transition under a different commit ID, same-message lookalike with different bytes, and original commit present but reverted at the release tip. Each case checks the edge budget and the landed tree result. Semantic equivalence remains unresolved.

The [multi-repository differential and WhatTheDiff controls](../tests/corpus/README.md) exercise five additional pinned histories, including a five-parent merge, historical raw tree modes and a real before/after JSON change.

### Pinned release comparison

On the Flask all-ref snapshot, trace commit `dbd4c2882593f6118103120aa96fa9acdf7deedb` at `src/flask/sansio/app.py`. The change updates a static type annotation. Native Git independently confirmed each tag's peeled commit, landed blob and original-commit ancestry.

| Release | Original in ancestry | Matching parent edges | Blob at release |
|---|---|---:|---|
| 3.1.2 | No | 0 | a2592fe4bd3751f1f15f4f63532dc24ecb8884b2 |
| 3.1.3 | Yes | 2 | 58cb87306293c40ad3f6f4082ec7beb74e3885d1 |

The 3.1.3 blob equals the fixed blob. The matching child commits are the original change and its merge into the receiving branch, `25642fd1fd65985fc98f95e64bc2c7ff353d6c2b`. Each match describes a parent-relative tree transition. The count alone cannot establish the number of independently authored fixes.
