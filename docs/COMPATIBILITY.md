# Compatibility matrix

| Adapter | Protocol family | Server versions | Query language | Import formats | Export formats |
|---|---|---|---|---|---|
| Elasticsearch | `elasticsearch-rest` | 6.x, 7.x, 8.x, 9.x | Elasticsearch DSL | JSON, NDJSON, CSV | JSON, NDJSON, CSV |
| OpenSearch | `elasticsearch-rest` | 1.x, 2.x | Elasticsearch DSL | JSON, NDJSON, CSV | JSON, NDJSON, CSV |
| Solr | `solr-rest` | 8, 9 | Solr parameters (`q`, `fq`, `sort`, `start`, `rows`) | JSON, CSV | JSON, CSV |

The manifest is the source of truth at runtime. A format or query language absent from the manifest is rejected before network or output creation. Solr CSV preserves fields returned by Solr, including its configured unique key, and does not synthesize an Elasticsearch `_id` column.

## Query workbench preview evidence

The [phase one verification record](releases/2026-12-22-phase-one-query-workbench.md)
covers real single-node Elasticsearch 6.2.4, 6.3.2, 6.6.1 and 8.6.1 on Windows,
using newly created loopback clusters and synthetic indices. A separate Rust
read-only probe was compared with Electron on 8.6.1. A restricted Basic
account on a separate 8.6.1 node verified successful connection tests, a
real 401, a forbidden resource returning 403 and a successful retry on an
allowed resource. OpenSearch and Solr window checks used HTTP fixtures.
Unit tests still cover additional versions.

Elasticsearch 7.x and 9.x, OpenSearch 1.x/2.x and Solr 8/9 still require
live tests. Authentication on other versions, TLS, pagination, transfer,
cluster management and installation require separate release checks.
