# Where did the TrendSink test go?

Grafana’s xk6 Prometheus remote-write extension deleted `pkg/remotewrite/trend_test.go` on November 22, 2022. Commit `626fcaa` is a single-parent commit on the captured main branch’s first-parent history. The same change removed the extension’s trend accumulator and switched to k6’s implementation. [Migration diff](https://github.com/grafana/xk6-output-prometheus-remote/commit/626fcaa29567fa950106a9c3d4050a20821907a5)

## What the tests protected

The removed test compared locally computed statistics with explicit expectations and k6’s output. The version declared in go.mod, k6 v0.41.0, already tested the upstream sink with multiple samples, including interpolated percentiles. [Removed test](https://github.com/grafana/xk6-output-prometheus-remote/blob/6c3f96add65cef26cf80fc157fa067de7c96f78b/pkg/remotewrite/trend_test.go) · [Dependency](https://github.com/grafana/xk6-output-prometheus-remote/blob/626fcaa29567fa950106a9c3d4050a20821907a5/go.mod) · [Upstream tests](https://github.com/grafana/k6/blob/v0.41.0/metrics/sink_test.go#L86)

The extension still owned the mapping from a statistic to its Prometheus series. Its rewritten mapping test used a single sample of 1.0 and expected 1.0 in all eight series. Swapping the values exported under the p90 and p95 labels would satisfy those assertions. The adjacent sorting test checked label order. This is a blind spot in the inspected historical tests. The actual mapping used the corresponding percentiles. [Mapping test](https://github.com/grafana/xk6-output-prometheus-remote/blob/626fcaa29567fa950106a9c3d4050a20821907a5/pkg/remotewrite/prometheus_test.go#L41) · [Mapping implementation](https://github.com/grafana/xk6-output-prometheus-remote/blob/626fcaa29567fa950106a9c3d4050a20821907a5/pkg/remotewrite/prometheus.go)

A distinguishing fixture would export samples 2 and 10 and check the named series with a floating-point tolerance. Under the pinned sink’s linear interpolation, p90 is 9.2 and p95 is 9.6.

## Reproduce the historical observation

The bare clone’s main tip was `9cf0f9efebdcc3609a10319decc62a51ea021350`. Kaona captured 194 commits and 1,085 reachable objects across the local roots. Replay and indexed history produced identical JSON. Native Git independently reported deletion of blob `6376196b1c15d5ab7adfac0d65f4dfedb40ed391` from parent `6c3f96a`. Discovery used Git to select a candidate file. The interpretation came from reading historical Go code. Historical tests and CI were not executed. [Capture](capture.json) · [Kaona path replay](replay.json)

```sh
git clone --bare https://github.com/grafana/xk6-output-prometheus-remote.git project.git
kaona investigate project.git --all-refs --store store > capture.json
snapshot=$(jq -r .snapshot capture.json)
file=pkg/remotewrite/trend_test.go
kaona replay --store store --snapshot "$snapshot" --path "$file" > replay.json
kaona index --store store --snapshot "$snapshot"
kaona history --store store --snapshot "$snapshot" --path "$file" --expect "$(jq -r .digest replay.json)"
git --git-dir=project.git diff-tree -r --no-renames --raw --no-abbrev 626fcaa^ 626fcaa -- "$file"
```

A later clone can have different refs. Compare the named commit and blob when the capture differs.
