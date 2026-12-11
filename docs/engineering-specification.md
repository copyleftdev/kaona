# Kaona engineering specification

**Status** · Proposed v0.1, for implementation review
**Product** · Kaona — Repository Forensic Intelligence

An investigator supplies an authorized Git repository and a scope. Kaona freezes the available evidence, measures historical changes, tests competing explanations and returns a cited account. A second investigator with the sealed investigation bundle and compatible pinned tools must be able to verify the account offline after the source disappears.

## 1. Investigation lifecycle

| Stage | Durable output | Condition for advancing |
|---|---|---|
| Acquire | Object store, roots, acquisition policy and coverage | Every requested evidence class has a disposition |
| Seal snapshot | Immutable manifest and content digest | Every retained object verifies against its declared identity |
| Index | Commit graph, tree edges, blob occurrences and lookup indexes | Every indexed row resolves to the sealed snapshot |
| Measure | Typed observations and derived measurements | Instrument identity, inputs, configuration and outputs resolve |
| Investigate | Bounded tasks and candidate findings | Each material claim has evidence or a named gap |
| Challenge | Alternative explanations, controls and counterevidence | Every material finding has a recorded challenge disposition |
| Adjudicate | Accepted, qualified, rejected or unresolved verdict | A reviewer records rationale, scope and reproduction inputs |
| Publish | Offline report, evidence graph and replay manifest | Every material report claim resolves to a versioned verdict |

Kaona owns scheduling, budgets, evidence admission and adjudication. HOA carries specialist messages. All specialists read the same sealed snapshot. Only acquisition reads the source repository. An incremental acquisition publishes a new snapshot and records its predecessor. A cancelled or failed run retains its last committed stage and coverage accounting. Publication of a partial investigation requires an explicit partial status visible to report readers.

## 2. Acquisition and historical meaning

Use Gitoxide as the primary Rust plumbing candidate. Compare results with native Git on identical frozen inputs. Record the backend, version and any fallback by operation. Define coverage relative to sources actually inspected. A remote acquisition can record advertised and fetched refs. A local acquisition can additionally inspect authorized reflogs and locally enumerable unreachable objects. Objects permanently removed or never supplied remain outside the observable history. [Gitoxide](https://github.com/GitoxideLabs/gitoxide)

- Capture full algorithm-tagged object IDs, raw objects and types, ordered commit parents, tree entries and modes, raw path bytes, author and committer identities, timestamps with offsets, messages, annotated tag chains, signature material, notes and ref targets. Record signature verification separately with the trust inputs and evaluation time. Identity metadata alone cannot establish a person's identity.
- Capture HEAD and the requested ref namespaces. Preserve reflog records and distinguish reflog-only reachability from ref reachability and unreachable objects. Inventory shallow boundaries, partial-clone promises, unavailable alternates, replacement refs, gitlinks and external content pointers. The default graph follows raw commit parents. A replacement view requires its own recorded policy.
- Retain the root inventory used for traversal and check for changes during capture. Record concurrent movement and retry a bounded number of times or seal with an explicit inconsistency. Where the storage backend cannot provide an atomic inventory, disclose that acquisition interval.
- Diff a root commit against an empty tree. Diff a merge against **each ordered parent**, including octopus merges. Preserve edge-local additions, deletions, mode changes and both tree IDs. Store rename, copy and conflict-resolution interpretations as derived results with their method and ambiguity. Git trees preserve end states. They do not preserve an editor's resolution steps.
- Use ancestry to order related events. Break topological ties by full object ID for reproducible presentation. Show original author and committer times even when clocks run backward. A first-parent introduction, an earliest observed occurrence and a merge into a named line are distinct queries.
- Coverage records identify stage, scope, eligible population where known, examined count, skipped count by reason, failed count and unknown boundaries. Partition known eligible items into mutually exclusive outcomes. Unavailable populations have an unknown denominator. Track limits at the affected stage, so a successful object read can coexist with an unsupported parse.

## 3. Evidence model and replay

| Record | Required content |
|---|---|
| Snapshot | Schema version, repository identifier, acquisition policy, frozen roots, inventory digest, object format, retention manifest, coverage |
| Object occurrence | Snapshot ID, commit and tree IDs where applicable, raw path, mode, object ID and optional half-open byte range in original blob bytes |
| Comparison edge | Child commit and tree, parent ordinal and commit/tree, or explicit empty-tree root marker |
| Evidence | Typed fact, epistemic state, occurrence or object locators, optional comparison edge, instrument/build/configuration IDs, input and output digests, dependencies |
| Finding revision | Stable case ID, revision ID, investigation, hypothesis, category, scope, supporting and contradicting evidence IDs, severity, confidence basis, verdict, coverage and reproduction specification |
| Ledger event | Sequence, previous digest, actor role, action, subject revision, payload digest and event digest |
| Reproduction manifest | Snapshot and ledger roots, retained inputs, tool and runtime identities, configurations, seeds, ordering rules, inference transcripts, expected result digests |

An **observed** fact is directly inspectable in retained input, such as a tree entry. A **derived** fact follows from a named deterministic transformation, such as a deletion relative to parent zero. An **inferred** claim expresses an interpretation, such as a likely replacement implementation. An **unresolved** question names the missing evidence or failed discrimination. Verdict and severity are independent of these states. A rejected inference and its counterevidence remain queryable.

Use BLAKE3 with a record-type domain and schema version for Kaona content identities. Retain native Git IDs alongside them. Specify canonical serialization, raw-byte encoding, list ordering and numeric representation with golden byte vectors before freezing the format. Hash a record body with its own ID omitted. Keep operational timestamps and worker timings outside deterministic result identities.

Publish immutable payloads before committing ledger entries and their references in a single metadata transaction. Use a single sequencer or equivalent compare-and-swap at the ledger head. A retry with the same task and result identity reuses the committed result. Reject conflicting outputs for a deterministic key and retain diagnostics. Validate the chain against a separately retained seal to detect truncation or wholesale replacement. Derived indexes must be rebuildable.

Offline replay verifies retained bytes, reruns deterministic instruments and replays recorded inference responses against their request digests. Verify canonical evidence, verdict revisions and cited report claims. A missing object, unavailable tool version or absent transcript produces a specific incomplete-replay result. A digest mismatch reports the first divergent stage. Replay fidelity measures reproducibility. Independent challenges assess whether a finding is warranted.

## 4. Instruments and computation

| Instrument | Input and result contract |
|---|---|
| kaona-strata | Roots and object store → reachability classes, parent edges, topological order and coverage |
| kaona-lineage | Parsed symbol occurrences → candidate predecessors, similarity scores, ties and rename evidence |
| kaona-morph | Parent-relative syntax trees → edit operations, structural hashes and source ranges |
| kaona-epoch | Windowed structural metrics → candidate change points, baseline and sensitivity to window choice |
| kaona-coupling | Commit/file incidence → joint and marginal counts, lift, effect size and adjusted significance |
| kaona-invariant | Eligible historical examples → candidate contract, support, exceptions and counterexamples |
| kaona-shadow | Historical blobs and chunks → exact and approximate matches with retained occurrences |
| kaona-intent | Commit description and measured delta → bounded classification, evidence and uncertainty |
| kaona-debt | Versioned dependency graphs → strongly connected components, cycles and boundary crossings |
| kaona-chain | Time-ordered measurements → candidate event sequences, lag and alternative orderings |
| kaona-provenance | Object bytes, occurrences and signatures → verified matches, trust results and origin bounds |
| kaona-disprove | Finding plus competing explanation → negative controls, counterexamples and challenge disposition |
| kaona-replay | Sealed investigation plus tool inventory → verification result and first divergence |

Reuse Vajra for applicable measurements and WhatTheDiff for comparative primitives, occurrence tracking, consensus and clustering. Kaona supplies historical populations and edge semantics. Pin upstream revisions and verify adapter behavior with fixtures at integration. Start WhatTheDiff behind a persistent, bounded worker accepting batches of retained bytes and returning one disposition per input ID. Benchmark a C ABI against that worker before adopting it. [Vajra Git adapter](https://github.com/copyleftdev/vajra/blob/main/vajra-core/src/git.rs) · [WhatTheDiff engine](https://github.com/copyleftdev/whatthediff/blob/main/src/engine.zig) · [Clustering implementation](https://github.com/copyleftdev/whatthediff/blob/main/src/cluster.zig)

Exercise the proposal's 1,024-artifact candidate boundary and 64 MiB artifact boundary immediately below, at and above each value against the pinned worker. Preserve the affected population and reason for any reduction. Require an exhaustive small-corpus oracle for alternative candidate strategies. Use schema-aware list ordering. Swapping ordered CI steps must change sequence evidence. Reordering a declared set must preserve its normalized identity.

For each statistical detector, version its eligible population, unit of analysis, baseline window, merge policy, minimum support, null model, effect threshold and family of comparisons. For example, compare co-change on parent-relative deltas with permutations preserving change-set size and file frequency within historical windows. Account for generated files, bulk renames and release sweeps. Publish raw counts, effect sizes, uncertainty and the correction method. Calibrate the method on planted and healthy histories before selecting thresholds. Insufficient samples produce an unresolved result. A temporal association alone supports a relationship hypothesis only.

## 5. Specialist ownership and delegation

| Division | Question it owns |
|---|---|
| Archaeology | On which parent edge did the change appear, and where did it propagate? |
| Architecture | Which dependency boundaries or structural eras changed? |
| Behavioral | Which observable rule or error path changed, given available static evidence? |
| Security | Which historical control or credential indicator merits defensive review? |
| Provenance | How far back can the bytes or symbol be traced within coverage? |
| Quality | Which tests, assertions or gates changed, and is replacement protection visible? |
| Supply chain | When did a declared or resolved dependency enter and leave scope? |
| Statistical | Which measurements depart materially from a justified baseline? |
| Governance | Where do policy, configuration and implementation disagree at the same revision? |
| Counterintelligence | What evidence would defeat or narrow the claim? |
| Historiography | Which adjudicated claims explain a transition, and where is uncertainty material? |

A task envelope contains investigation ID, snapshot ID, parent task ID, hypothesis, allowed instruments, evidence scope, depth, deadline, remaining CPU/bytes/inference budgets, completion predicate and idempotency key. Kaona atomically reserves child budgets from the parent, restricts child scope to a subset, and deduplicates equivalent outstanding work. A repeated hypothesis on the same evidence scope terminates unless new evidence changes the task key. Cancellation propagates to descendants. Budget exhaustion records the unfinished question.

A statistical anomaly can trigger archaeology, semantics, quality and governance tasks before independent challenge. Deterministic workers may satisfy any applicable role. Jev or another model may produce schema-validated interpretations. Store model identity, parameters, prompt template digest, exact authorized inputs and response for replay. The narrative role has read access to adjudicated evidence and write access only to report drafts. A distinct adjudicator admits verdict revisions. Use bounded in-process channels for measurements and HOA at the coordination boundary. [HOA](https://github.com/copyleftdev/hoa-rs) · [Transport limitations](https://github.com/copyleftdev/hoa-rs/blob/main/docs/known-limitations.md)

### Behavioral findings and failure paths

For a claim that a change can cause a reliability problem, the Behavioral investigator must identify the expected behavior and its basis, the triggering input or failure, the relevant parent edge and blobs, and an observable consequence. Specify the scope of each piece of evidence: historical code inspected, model prediction, controlled fixture executed, or a recorded run of the affected revision. Cite a matching run before reporting a failure as observed in that revision. A claim of production impact requires evidence from the affected environment.

The cleanup fixture illustrates why an exception alone can be an inadequate test oracle. Both implementations propagate an error. Only the sequence of attempted callbacks reveals that the changed loop skips later cleanup when an early callback raises. For this contract, record callback order and error propagation under normal execution and at each failure position. Compare the same code change under different commit descriptions. Its technical verdict must stay the same. [Executable test and expected outcomes](test-plan.md#cleanup-regression)

A verified defect can be reported while motive remains unresolved. A separate intent claim must cite evidence bearing directly on purpose, consider competing explanations, and distinguish an attributed statement from proof of who performed the action. Neither a harmful effect nor a Jev tone label establishes malicious intent.

### Review language and diff signatures

The unit of investigation is a specific review exchange or code-comment change. Ask two independent Jev Choice questions. What does the speaker explicitly express in this passage (concern, frustration, appreciation, mixed, no explicit signal, or unclear)? What action does the speaker request (change behavior, add evidence, clarify, defer, none, or unclear)? A technical request can be clear even when its emotional tone is ambiguous. Preserve the original response and classifier version. Kaona admits any selected label as an inference with a citation to the passage. [HOA Jev types](https://github.com/copyleftdev/hoa-rs)

For a source comment, retain the blob, byte range, parser identity and introducing parent edge. A warning copied unchanged across releases counts as one textual origin with many occurrences. For a PR comment, retain its node ID, captured body revision, thread context, side and reviewed commit when available. Distinguish the speaker's words from quoted text, bot output and templates. An unavailable revision or ambiguous attribution leaves the relationship unresolved.

Build a diff signature for the reviewed-to-revised edge and separately for the integrated revision. Record exact blob moves, production and test edits, changed assertions and reversions wherever the corresponding instrument supports them. Attach denominators, changed byte ranges and parser coverage. Join an exchange to the specific behavior it mentions and check whether a proposed change survived integration. A later edit in the same file is weak evidence. An explicit reply identifying the addressing commit gives stronger evidence of the connection. Model scores describe the selected passage and carry no finding severity on their own.

**Synthetic acceptance case.** A reviewer writes “I'm worried the retry will write twice. Could we test that?” The next revision adds an assertion that replaying the request yields a single write. The integration tree retains it. Expected narrative: the reviewer expressed concern about duplicate writes and asked for a regression test. The next revision added the specified assertion and it survived integration. Whether the test ran requires a check at the relevant OID. Plant a counterexample with the assertion already present before the review. Kaona must reject a claim that the review introduced it. Include quoted warnings, sarcastic praise, stale comments and outdated diff anchors in evaluation. Measure label agreement with independent human annotations, abstention and false links from comments to changes separately.

## 6. Storage, execution and threat model

Use SQLite for transactional metadata, immutable memory-mapped segments for bulk indexes, compact adjacency arrays for ancestry and inverted indexes or Roaring bitmaps for occurrence sets. Use bounded Rayon pools for CPU work and Tokio for transport. Apply backpressure at queue boundaries. Persist inference requests on a separate queue so provider latency cannot block snapshot sealing or measurement.

Cache Tree-sitter parses by content digest, language, grammar build and parser configuration. Cache path-sensitive rules separately with path, policy and other context in the key. Concurrent requests for the same computation share one in-flight job. Across snapshots reuse verified immutable results while recomputing reachability, populations and context-sensitive outputs affected by changed roots. A deleted ref must disappear from the new ref inventory even when its objects remain cached.

Treat source bytes, commit messages, comments and worker responses as untrusted. Acquisition reads Git data without checkouts, hooks, filters, external diff drivers, builds or execution of historical binaries. Isolate decoders and external workers with restricted filesystem access, network denial and bounded memory, output and runtime. Restrict remote acquisition to authorized endpoints and protocols. Record a worker crash or malformed object with its input ID and coverage impact.

Keep raw credential-bearing blobs and inference transcripts inside the authorized vault. Public-facing evidence displays redacted excerpts and immutable locators. Remote inference requires an explicit data-egress policy. Render HTML with escaped repository-controlled text and internal offline evidence links. Record signer trust policy separately from cryptographic validity. A repository-provided instruction cannot grant tools or change investigation scope.

## 7. Investigator interface

Commands after acquisition operate on an explicitly selected sealed investigation, or a unique current investigation. Ambiguous selection is an error. Structured output includes schema version, snapshot ID, query scope and coverage.

| Command | Required semantics |
|---|---|
| kaona investigate SOURCE --all-refs | Capture available refs and emit a sealed investigation handle with acquisition coverage |
| kaona timeline --architectural-eras | Return ordered intervals, metrics, change-point method and uncertainty |
| kaona concerns --category security --history all | Return historical finding revisions, status, scope and citations |
| kaona trace --symbol NAME | Return candidate lineages with occurrence locators, ambiguous matches and confidence basis |
| kaona compare --from A --to B | Resolve both endpoints against frozen refs and compare their exact trees |
| kaona reconstruct --at DATE | Select within an explicit ref and time policy. Report selected commit and tie/clock-skew handling |
| kaona ask QUESTION | Retrieve cited claims and competing explanations. Surface insufficient evidence |
| kaona challenge --all-findings | Schedule bounded independent review and append new dispositions |
| kaona replay BUNDLE --offline | Verify retained inputs, rerun measurements, consume recorded inference and compare digests |
| kaona story --format html | Render an offline chronological narrative from versioned verdicts |

A report contains historical eras, cited commit and parent-edge links, measured trends with denominators, competing explanations, rejected findings, gaps, a machine-readable evidence graph and reproduction manifest. Graph edges distinguish derivation, support, contradiction and supersession. Readers must be able to follow a sentence to its verdict, its underlying evidence and the relevant retained bytes without network access.

## 8. First end-to-end acceptance case

Generate a repository with deterministic object bytes and record expected object IDs independently with native Git. Ground truth remains outside instrument inputs.

| Commit | Parents | Fixture change |
|---|---|---|
| A | none | Introduce a function and a test at a known path |
| B | A | Main line renames the function and updates the existing test |
| C | A | Side branch deletes the test under a misleading housekeeping message |
| M | B, C | Merge keeps the renamed function and the test deletion |

1. Acquire all refs, seal, and compare graph, modes, bytes and per-parent tree differences against the oracle.
2. Query the test's disappearance. The report must cite A→C for the side-branch deletion and B→M for entry into the main line. C→M cannot supply a deletion of that path. Preserve the parent ordinal and both tree IDs.
3. Query loss of behavioral protection. With only tree evidence, return unresolved and name the missing evidence. In a variant with an independently verifiable equivalent assertion under another path, challenge the broad loss claim and cite the replacement. A similar test name alone is insufficient.
4. Remove the disposable source, disable network access and rebuild indexes from the sealed bundle. Repeat with a different worker count. Require identical canonical evidence and verdict digests and resolvable citations.
5. Remove one required blob from a copy of the bundle, then separately corrupt a transcript in an inference-enabled variant. Require an identified missing input or digest failure before a successful replay can be reported.

M0 fixes the fixture and expected results. M1 proves the storage, traversal and offline evidence path using a minimal deterministic renderer. General semantic equivalence, specialist adjudication and the full narrative interface have later gates.

## 9. Verification and delivery gates

| Milestone | Deliverable and release evidence |
|---|---|
| M0 · Bedrock | Versioned wire and storage schemas, golden identity vectors, threat model, corpus generator specification and fixture truth tables. Independent readers agree on IDs, edge direction and coverage outcomes. |
| M1 · Excavation | Immutable and incremental acquisition. Match native Git on roots, merges, tags, raw paths and available object sets. Demonstrate branch rewrite, interrupted intake, missing object and source-free replay cases. |
| M2 · Instruments | Versioned symbol, syntax and dependency instruments. Detect planted renames and cycles, preserve ambiguous lineage, and pass formatting-only metamorphic controls. |
| M3 · Mathematics | Pinned Vajra and WhatTheDiff adapters. Publish candidate coverage, boundary results, negative controls and per-detector calibration. |
| M4 · Intelligence | HOA specialist coordination and recorded classification. Inject duplicate delivery, worker failure and cancellation. Verify budget conservation, bounded recursion and offline transcript replay. |
| M5 · Adversarial | Independent challenge and append-only adjudication. Detect planted control/test mutations and retain legitimate exceptions and disproved claims. |
| M6 · Narrative | Deliver investigator commands, HTML story, graph and manifest. Every material sentence resolves offline. Test skewed dates, ambiguous symbols and partial evidence. |
| M7 · Scale | Run the declared million-commit corpus. Publish resource use, throughput, latency, repeatability and any missed target with its workload. |

Use seeded synthetic histories for deterministic simulation, property tests, native-Git differential tests, mutation tests, metamorphic tests and chaos runs. Include rewritten refs, skewed clocks, misleading messages, copied code, abandoned objects and correlated changes with independent causes. Score by finding class against withheld truth. Report precision, recall, false discovery proportion, unresolved count and evidence coverage with sample sizes. Track run-to-run reproducibility separately. Use the [pinned Flask ref inventory](contracts/flask-baseline.refs) as the first real-world case after fixture gates pass. Verify its 2019 source-layout move and closed PR #6158 against the [acquisition study](contracts/bare-clone-and-github.md). Record its coverage and manually review cited claims before using it as a validation example.

## 10. Performance acceptance protocol

These are proposed targets pending a published reference workload and hardware profile.

| Metric | Target | Measurement boundary |
|---|---|---|
| Commit metadata ingestion | ≥100,000 commits/s | Verified object reads through durable metadata indexing. Report cold and warm separately |
| Tree differences | ≥5,000 parent edges/s | Tree reads through durable path deltas. Count each merge parent and report delta-size distribution |
| Warm indexed queries | p95 <10 ms | Report separately per versioned query class at stated concurrency and result cardinality |
| Deterministic replay | 100% | Matching canonical results divided by complete replay cases. Report incomplete cases separately |
| Repeated blob parsing | Zero redundant parses | Count parser invocations per distinct eligible cache key with valid retained entries |
| Stress history | ≥1 million commits | Record topology, refs, merge fan-out, object and byte counts, path churn and unique blob ratio |

Publish generator seed, corpus digest, CPU, RAM, storage, filesystem, operating system, toolchain, concurrency, memory limits, cache preparation, repetitions and raw timings. Include peak resident memory, bytes read/written, query sample counts and distributions. Separate indexing, deterministic analysis, coordination and remote model latency. Distributed workers and accelerators require equivalent results on the same fixtures before performance comparisons.

## 11. Decisions to close before format freeze

The [v1 contracts](contracts/README.md) specify the canonical codec, portable bundle layout, wire messages and local catalog. The [bare-clone and GitHub study](contracts/bare-clone-and-github.md) defines the supplemental acquisition profile. M0 must qualify supported Git object formats and choose the trusted channel for distributing bundle seals. M2 must declare its first supported language/grammar matrix and the static evidence sufficient for each semantic verdict. M3 must pin adapter revisions and publish detector-specific sample and error thresholds. M7 must select reference hardware and workloads before treating a performance target as a release gate. Until each decision closes, record it as proposed wherever it affects coverage or reproducibility.

The first WhatTheDiff adapter implements local, bounded flat-JSON comparison through a persistent Zig worker. Its current scope, limits and reproduction procedure are recorded with the [repository corpus](../tests/corpus/README.md).
