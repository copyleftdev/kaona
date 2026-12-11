# Homebrew’s first year

We studied the archived Homebrew/legacy-homebrew repository. Two analysis refs pin the commits returned by GitHub for the default branch at the end of June and December 2009. They are date checkpoints created for this study. June is an ancestor of December. KILO captured all local refs in this two-ref bare repository and verified 7,947 reachable objects covering 1,439 commits. Historical code remained unexecuted. [Archive](https://github.com/Homebrew/legacy-homebrew)

| Checkpoint | Commit | Direct Library/Formula/*.rb files | Files containing a line starting with depends_on after optional whitespace |
|---|---|---:|---:|
| June 30 | 4b587c59431d55a574116f1f0f8ca8dac182489c | 35 | 0 |
| December 31 | ee7f610914012db6bc8b046f150d5f0ddea7b499 | 406 | 116 |

Max Howell’s September 21 change introduced class-level depends_on declarations. Another commit that day migrated 21 formula files. Adam Vandenberg’s November 19 change exposed dependency lookup through brew deps. December’s CouchDB recipe declares SpiderMonkey, ICU4C and Erlang. This is evidence of dependencies becoming inspectable package metadata. The lexical count measures adoption of that syntax and leaves dependencies expressed in other ways uncounted. [Declaration](https://github.com/Homebrew/legacy-homebrew/commit/68108e109839a901313b9933cbb1e3202aed90cf) · [Migration](https://github.com/Homebrew/legacy-homebrew/commit/6a6e571929d125b25bf5d07d0d1906ce3b168294) · [Command](https://github.com/Homebrew/legacy-homebrew/commit/b6ca4dcf81476ede2b63ca86e12d01de57e826f0)

KILO traced the November commit into the December checkpoint. The CLI file changed again before December 31, so the exact post-change blob comparison returned false. Inspecting the December tree confirmed the deps dispatch at bin/brew line 274. Native Git’s raw-tree oracle independently reproduced all 178 indexed path changes for bin/brew and all 94 for Library/Homebrew/formula.rb. [December CLI](https://github.com/Homebrew/legacy-homebrew/blob/ee7f610914012db6bc8b046f150d5f0ddea7b499/bin/brew#L274)

KILO’s first-parent timeline examined 1,433 commits. Both merge subjects were excluded by its GitHub PR pattern. A separate native Git count over the entire reachable DAG yielded 180 distinct raw author names and 646 commits whose author name differed from the committer name. Of these, 169 recorded Adam Vandenberg as author and Max Howell as committer. Names are literal Git fields. The evidence establishes repeated attribution in those two roles; review, communication and live pairing remain unknown. [Example commit](https://github.com/Homebrew/legacy-homebrew/commit/c25dd8e5a07f5deae0987c2d570077246fad1f7e) · [KILO timeline](timeline.json) · [Graph receipt](graph-receipt.json)

To reproduce, fetch the two full commit IDs above into a bare repository as refs/heads/as-of-2009-06-30 and refs/heads/as-of-2009-12-31, point HEAD to the latter, and run kilo investigate with --all-refs. Index the emitted snapshot, then query history for the two literal paths. For the attribution comparison, use git log on the December pin with --format='%an%x09%cn' and group identical pairs. No later release history, PR API population or historical CI records were included.

## Reproducing attribution inside KILO

The offline developer-timeline --attribution mode reproduced the full 1,439-commit population, including all 169 Adam Vandenberg author / Max Howell committer citations. The [attribution graph receipt](attribution-receipt.json) points to the graph file. The [independent verifier](check-attribution.py) takes the bare Git repository path and graph file path and checks every cited commit, timestamp, raw author and committer name, every graph role pair, and the aggregate counts.
