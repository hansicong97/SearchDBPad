# Compatibility matrix

| Adapter | Protocol family | Server versions | Query language | Import formats | Export formats |
|---|---|---|---|---|---|
| Elasticsearch | `elasticsearch-rest` | 6.x, 7.x, 8.x, 9.x | Elasticsearch DSL | JSON, NDJSON, CSV | JSON, NDJSON, CSV |
| OpenSearch | `elasticsearch-rest` | 1.x, 2.x | Elasticsearch DSL | JSON, NDJSON, CSV | JSON, NDJSON, CSV |
| Solr | `solr-rest` | 8, 9 | Solr parameters (`q`, `fq`, `sort`, `start`, `rows`) | JSON, CSV | JSON, CSV |

The current Windows client gates operations using native session capabilities. The matrix describes target versions. Evidence below belongs to the named historical builds. Solr CSV preserves fields returned by Solr, including its configured unique key, and does not synthesize an Elasticsearch `_id` column.

## Historical query workbench preview evidence

The [phase two report](releases/2026-12-23-phase-two-workbench.md)
separates the Electron window, the Rust read-only transport and the
Tauri window. The table above describes Electron. The native preview
has its own [read-only limits](../native/transport/README.md), including
single-resource queries and an 8 MiB response ceiling.

The [phase one verification record](releases/2026-12-22-phase-one-query-workbench.md)
covers real single-node Elasticsearch 6.2.4, 6.3.2, 6.6.1 and 8.6.1 on Windows,
using newly created loopback clusters and synthetic indices. A separate Rust
read-only probe was compared with Electron on 8.6.1. A restricted Basic
account on a separate 8.6.1 node verified successful connection tests, a
real 401, a forbidden resource returning 403 and a successful retry on an
allowed resource. OpenSearch and Solr window checks used HTTP fixtures.
Unit tests still cover additional versions.

The phase two preview did not include live tests on Elasticsearch 7.x and 9.x, OpenSearch 1.x/2.x or Solr 8/9. Later read comparisons are listed below. Authentication on other versions, TLS, pagination, transfer,
cluster management and installation require separate release checks.

## SearchDBPad Native 0.5.0-rc.2 on Windows x64

This section covers the independent GPUI candidate. The earlier table and
preview notes keep their original scope. The [verification record](releases/2026-12-24-gpui-rc2.md)
links the live and simulated cases separately. The release uses the [desktop
transport capabilities](../native/transport/README.md#desktop), leaving
the default N2 feature set read-only.

| Engine | Verified versions | Topology and writes | Basic roles |
| --- | --- | --- | --- |
| Elasticsearch | 6.2.4, 6.3.2, 6.6.1, 6.8.23 | Single-node queries and document operations, two-node shard tests, legacy templates | 6.8.23 |
| Elasticsearch | 7.17.29, 8.6.1, 9.2.0 | Single-node and two-node checks, version-aware templates, operations and tasks | All three listed versions |
| OpenSearch | 1.3.20, 2.19.3 | Single-node and two-node checks, distribution detection, management and tasks | Both versions with the security plugin |
| Solr | 8.11.4, 9.9.0 | Standalone Core with `id`, single-node Cloud with two logical shards and `sku`, soft and hard commit | Both standalone versions |

All 13 engine and topology combinations ran real query, pagination,
original response, document conflict, transfer and workbench checks on new
loopback fixtures. Each transfer used at least 100 MiB and 10,000 documents.
Tests distinguish a cancelled client HTTP request from a separately
observed server-side reindex cancellation. In an additional [direct ES 8.6.1
search check](../tests/gpui/search-task.cjs), each of the two comparison EXEs stopped three
active searches with Esc and let three finish. All six stops showed a terminal
`cancelled=true` on the server. All six controls showed `cancelled=false`.
Other topologies and the latency proxy have no such ordinary search evidence.
The HTTPS trust and hostname
checks used an ephemeral TLS proxy to live ES 8.6.1 and OpenSearch 2.19.3.

[Three-way read comparisons](../tests/gpui/same-node.cjs) used each of these
13 topologies. Electron 0.4.1, the current Electron workbench and the N2 CLI
saw the same resources, schema fields, Solr primary keys, two sorted pages and
empty results. The regular portable EXE read the same four synthetic documents
on each node. The [production checks](../tests/gpui/production.cjs) compare
returned keys and status, visible key widths and row markers, and verify that
changing tabs or connections makes no unexpected requests.

One ES 8 credentials window in RC.1 timed out after saving. The cause remains
unresolved. The full RC.2 window series passed all 32 scenarios. Four additional
ES 8 credential checks passed with fresh profiles and nodes. Coverage applies to the named versions and test roles.
It does not establish compatibility with every patch level, production proxy,
multi-machine cluster, account policy, GPU, IME or DPI configuration. The
[Windows x64 default](releases/2026-12-24-windows-default.md) uses upstream GPUI. Its independently packaged EXE repeated the 13 live read scenarios, three ES 8.6.1 server-side search cancellations and three natural completions. Those results are separate from the two comparison EXEs above. It has a separate profile. No Electron configuration is migrated automatically.
