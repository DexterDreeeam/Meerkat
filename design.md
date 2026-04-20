# Meerkat — Design Document

## Overview

Meerkat is a file system monitor and content search tool built in Rust.
It watches collections of directories, indexes text-based source files,
and provides fast substring/phrase search across all indexed content.

**Key principles:**
- **Low memory usage** — index lives on disk (SQLite), not in RAM
- **High performance** — parallel scanning, batched DB writes, SIMD search
- **Almost accurate** — eventual consistency (~150ms lag on changes); no false negatives for indexed files

---

## Architecture

```
┌──────────────────────────────────────────────────────────┐
│                     meerkat (CLI binary)                 │
│   start │ stop │ enlist │ search                        │
└────────────────────┬─────────────────────────────────────┘
                     │ IPC (JSON-over-TCP, 127.0.0.1)
┌────────────────────▼─────────────────────────────────────┐
│               Daemon Process  (meerkat --daemon)         │
│  ┌──────────┐  ┌──────────┐  ┌──────────┐  ┌─────────┐  │
│  │ Watcher  │  │ Scanner  │  │ Indexer  │  │Searcher │  │
│  └────┬─────┘  └────┬─────┘  └────┬─────┘  └────┬────┘  │
│       └─────────────┴─────────────┴──────────────┘       │
│                      StorageManager                       │
│            (one DirStorage per enlisted dir)              │
└──────────────────────────────────────────────────────────┘
```

---

## Crate Structure

```
Meerkat/
├── Cargo.toml                 workspace root
├── meerkat-core/              library: cdylib (DLL) + rlib
│   └── src/
│       ├── storage/           database management (core component)
│       ├── config/            MeerkatConfig (TOML-backed)
│       ├── daemon/            IPC server, daemon lifecycle
│       ├── watcher/           filesystem event monitor
│       ├── scanner/           parallel directory walker
│       ├── indexer/           file content → DB writer
│       ├── searcher/          fan-out FTS query engine
│       └── ffi/               C-compatible exports for future GUI
└── meerkat/                   CLI binary (links meerkat-core as rlib)
    └── src/
        ├── main.rs
        └── commands/          start / stop / enlist / search
```

`meerkat-core` is compiled as both `cdylib` (DLL for non-Rust hosts) and `rlib`
(static link for the `meerkat` binary). Future GUI apps load the DLL directly.

---

## CLI Commands

| Command | Description |
|---|---|
| `meerkat start [--restart]` | Spawn daemon subprocess; wait up to 5s for ready signal |
| `meerkat stop` | Send Stop via IPC; daemon removes PID/port files and exits |
| `meerkat enlist <path>` | Register a directory for monitoring and indexing |
| `meerkat search <query> [--limit N] [--json]` | Search all indexed directories |

---

## Daemon Process

The daemon is the same `meerkat` binary invoked with the hidden `--daemon` flag.
`meerkat start` spawns it as a detached subprocess and waits for `~/.meerkat/daemon.port` to appear.

**Startup sequence:**
1. Open `StorageManager` → `~/.meerkat/global.db`
2. Restore all previously enlisted directories from `global.db`
3. Write `daemon.pid`
4. Bind TCP listener on `127.0.0.1:<ipc_port>` (default 17897)
5. Write `daemon.port`
6. Enter IPC accept loop

**Runtime files:**
```
~/.meerkat/
├── config.toml      user configuration
├── daemon.pid       PID of running daemon
├── daemon.port      actual IPC port
├── global.db        enlisted dirs + scan checkpoints
└── indices/         one subdirectory per enlisted dir
```

---

## IPC Protocol

JSON-over-TCP, one request per line, one response per line.

**Request:**
```json
{ "id": 1, "cmd": { "type": "enlist", "path": "/src/myproject" } }
```

**Response:**
```json
{ "id": 1, "result": { "Ok": { "enlisted": "/src/myproject" } } }
```

**Command types:** `ping` · `stop` · `enlist` · `status` · `search`

---

## Storage Component

The most critical component. Central owner of all database handles.

### Disk Layout

```
~/.meerkat/
├── global.db
└── indices/
    └── <64-char SHA256 of canonical path>/
        ├── meta.db      file registry
        └── fts.db       full-text search index
```

Each enlisted directory gets its own subdirectory named with the **full 64-character
lowercase hex SHA256** of the directory's canonical absolute path. No truncation.

### Path Hashing

```
sha256(canonicalize(path).to_string()) → 64-char hex
```

Canonicalization failure falls back to lexical normalization (resolves `.` and `..`
without filesystem access). This ensures the hash is stable and unique per directory.

### StorageManager

Single instance in the daemon. Owns all DB handles.

```
StorageManager
├── root: PathBuf                           (~/.meerkat)
├── global: GlobalDb                        (global.db)
└── dir_stores: RwLock<HashMap<sha256, Arc<DirStorage>>>
```

Key methods:
- `open(root)` — create directory structure, open global.db, run migrations
- `get_or_open_dir(path)` — idempotent; creates sha256 subdir and DBs if needed
- `get_by_hash(sha256)` — fast lookup of an already-open DirStorage
- `remove_dir(path)` — close handles, delete `indices/<sha256>/`, remove from global.db
- `restore_from_global()` — re-open all enlisted dirs on daemon restart
- `storage_path_for(path)` — deterministic path: `root/indices/sha256(path)`

### GlobalDb (`global.db`)

Tracks enlisted directories and scan progress.

```sql
enlisted_dirs (id, path, path_sha256, enlisted_at, scan_status)
scan_checkpoints (dir_id, last_scanned_dir, files_processed, bytes_processed, updated_at)
```

`scan_status` ∈ `{pending, scanning, ready, error}`

Single `Mutex<Connection>`, WAL mode. Low write contention (metadata only).

### DirStorage (per directory)

Owns `meta.db` + `fts.db` for one enlisted directory.

```
DirStorage
├── sha256: String          full 64-char hash
├── root_path: PathBuf      enlisted canonical path
├── store_path: PathBuf     ~/.meerkat/indices/<sha256>/
├── meta: MetaDb
└── fts: FtsDb
```

Key methods:
- `upsert_file(record, content)` — write meta then FTS in coordinated sequence
- `remove_file(rel_path)` — remove from both meta and FTS
- `search(query, limit)` — delegate to FtsDb
- `stats()` — combined meta + FTS statistics

### MetaDb (`meta.db`)

File registry for delta detection. Avoids re-indexing unchanged files.

```sql
files (id, rel_path, mtime_ns, size_bytes, xxhash64, status, chunk_count, indexed_at)
```

Delta detection strategy:
1. Compare `mtime_ns` — if unchanged, skip entirely (no disk read)
2. If mtime changed, read file and compare `xxhash64` — skips re-index of `touch`-ed files
3. If hash changed — delete old FTS rows, insert new content

`status` ∈ `{pending, indexed, too_large, binary, failed}`

### FtsDb (`fts.db`)

Full-text search using **SQLite FTS5 with trigram tokenizer**.

```sql
CREATE VIRTUAL TABLE content USING fts5(
    file_id    UNINDEXED,
    chunk_idx  UNINDEXED,
    line_start UNINDEXED,
    body,
    tokenize = 'trigram'
);
```

The trigram tokenizer (SQLite 3.34+) splits text into overlapping 3-character sequences,
enabling arbitrary substring search — essential for code (`my_malloc_impl` matches `malloc`).

**Large file chunking:**
Files exceeding `chunk_lines` (default 1000 lines) are split into overlapping chunks
with `chunk_overlap` (default 50 lines) overlap to prevent missed matches at boundaries.
Each chunk is one FTS5 row with `line_start` recording its absolute line number.

**Search query:** `SELECT ... FROM content WHERE body MATCH '"term"' ORDER BY rank LIMIT N`

FTS5's `rank` column provides BM25 scoring. `snippet()` function extracts context around matches.

### Schema Migrations

All DDL is versioned. Every DB open runs the migration runner:
1. Read `MAX(version)` from `schema_version` table
2. Apply all migrations with `version > current` in order
3. Insert the new version after each successful migration

Migration SQL files are embedded in the binary via `include_str!()`.

### Connection Strategy

| DB | Writer | Reader |
|---|---|---|
| `global.db` | `Mutex<Connection>` | Same connection (low contention) |
| `meta.db` | `Mutex<Connection>` WAL | Separate read `Connection` for delta scan |
| `fts.db` | `Mutex<Connection>` WAL | Separate read `Connection` for search queries |

WAL mode: readers never block writers; writers never block readers.
`synchronous=NORMAL` with WAL is safe against crashes and faster than `FULL`.

---

## Watcher (future milestone)

Multi-threaded design for handling event storms (large git checkouts, builds).

```
OsWatcher (notify crate)
    ↓ raw events
EventQueue (bounded channel, cap=32768)
  + PathDedup (DashMap<PathBuf, (EventKind, Instant)>)
    ↓ deduplicated batch every 25ms
EventRouter: path_hash % N_SHARDS
    ↓
[Worker 0..N] each: per-path debounce (150ms) → IndexTask → DirStorage
```

**PathDedup:** If a `Modified` event for path X arrives while one is already pending,
the duplicate is dropped. A `Deleted` event supersedes any pending `Modified`.
This reduces 50K events (large checkout) to ~1K dispatch tasks.

**Sharding:** `shard = xxhash(path) % num_cpus`. All events for one file always
go to the same worker — no cross-worker coordination needed.

**Backpressure:** When the event queue is full, the ingester pauses briefly rather
than dropping arbitrary events. Oldest duplicate events are evicted first.

OS backends: inotify (Linux) · FSEvents (macOS) · ReadDirectoryChangesW (Windows).

---

## Scanner (future milestone)

Parallel work-stealing directory walker with checkpointed progress.

```
ScannerManager
└── rayon ThreadPool (num_cpus - 1 threads)
        Work queue: BFS, shallow dirs first
        Per file: mtime check → xxhash check → batch upsert
        Checkpoint flush every 1000 files → global.db
```

**Batch size:** 200 files per SQLite transaction (10–50× faster than per-file commits).
**Resumable:** Crash-restart resumes from `scan_checkpoints.last_scanned_dir`.
**Binary detection:** Extension whitelist → sniff first 512 bytes for null bytes.

---

## Indexer (future milestone)

Incremental writer triggered by Scanner batches and Watcher events.

- Reads file content via `memmap2` for large files (avoids double-buffering)
- Computes `xxhash64` for delta detection
- Chunks content → `DirStorage::upsert_file()`
- Files > `max_file_size_bytes` (default 1MB) → status `too_large`, skipped

---

## Searcher (future milestone)

Fan-out across all enlisted `DirStorage` instances in parallel (rayon).

```
search("malloc")
    ↓ for each DirStorage (parallel)
      FtsDb::search("malloc", limit)   → Vec<FtsRow>
      resolve file_id → rel_path via MetaDb
      compute abs_path = root_path / rel_path
    ↓ merge + re-rank by BM25 score
    ↓ deduplicate overlapping enlisted dirs
    ↓ return top N SearchResult
```

---

## Configuration (`~/.meerkat/config.toml`)

| Key | Default | Description |
|---|---|---|
| `max_file_size_bytes` | 1048576 (1MB) | Files larger than this are not indexed |
| `extensions` | cpp,hpp,h,c,cs,java,kt,rs,go,py,js,ts,txt,md,… | Indexable file extensions |
| `exclude_dirs` | .git, node_modules, target, .idea, … | Directory names to skip |
| `watcher_workers` | num_cpus | Number of watcher shard workers |
| `debounce_ms` | 150 | Suppress duplicate events per path |
| `scan_batch_size` | 200 | Files per DB transaction |
| `chunk_lines` | 1000 | Max lines per FTS chunk |
| `chunk_overlap` | 50 | Overlapping lines between chunks |
| `ipc_port` | 17897 | Daemon IPC TCP port |

---

## FFI / DLL Interface

`meerkat-core` exposes a stable C ABI for future non-Rust GUI consumers.

```c
MeerkatHandle* meerkat_create(const char* config_path);  // null = use default
void           meerkat_destroy(MeerkatHandle* h);
char*          meerkat_status(const MeerkatHandle* h);   // returns JSON
void           meerkat_free_string(char* ptr);
```

Memory rule: strings returned by `meerkat_*` functions must be freed with `meerkat_free_string`.
All strings are UTF-8, null-terminated.

---

## "Almost Accurate" Contract

| Scenario | Behavior |
|---|---|
| File added, not yet indexed | Will not appear — max ~150ms lag from watcher debounce |
| File deleted, index not yet updated | May appear as stale result; verified by caller on open |
| File modified during active search | Results reflect pre-modification content |
| Files > `max_file_size_bytes` | Skipped silently; logged at debug level |
| Binary files passing extension filter | Detected by null-byte sniff; status set to `binary` |
| FTS5 trigram false positive | Cannot occur — FTS5 verifies matches internally |

**Guarantee:** No false negatives for files that have been fully indexed.
Transient misses only during the debounce/indexing window after a change.

---

## Key Dependencies

| Crate | Purpose |
|---|---|
| `rusqlite` (bundled) | SQLite with FTS5; bundled build includes FTS5 + trigram tokenizer |
| `sha2` | SHA256 for path hashing |
| `xxhash-rust` | xxHash64 for fast file content change detection |
| `notify` | Cross-platform filesystem event backend |
| `rayon` | Work-stealing parallel scanner thread pool |
| `dashmap` | Lock-free concurrent HashMap for event deduplication |
| `crossbeam-channel` | Bounded MPSC channels for event queues |
| `memmap2` | Memory-mapped file reads for large files |
| `serde` + `serde_json` | IPC protocol serialization |
| `clap` | CLI argument parsing |
| `toml` | Configuration file parsing |
| `dirs-next` | Cross-platform home directory resolution |
| `thiserror` / `anyhow` | Structured and contextual error handling |
| `log` + `env_logger` | Leveled logging (set via `RUST_LOG`) |

---

## Milestones

| Milestone | Status | Description |
|---|---|---|
| Project scaffold | ✅ Done | Workspace, all crates, storage component fully implemented |
| Storage layer | ✅ Done | GlobalDb, MetaDb, FtsDb, DirStorage, StorageManager, migrations |
| CLI + IPC | ✅ Done | `start` / `stop` / `enlist` / `search` commands, JSON-over-TCP daemon |
| Watcher | 🔲 Next | Multi-threaded event monitor with dedup and sharded workers |
| Scanner | 🔲 Next | Parallel BFS walker, delta detection, checkpointed progress |
| Indexer | 🔲 Next | Content reader, chunker, batch FTS writer |
| Searcher | 🔲 Next | Fan-out search, result merging, ranking |
| Full integration | 🔲 Future | End-to-end: enlist → scan → watch → search |
| GUI support | 🔲 Future | Load `meerkat-core.dll` from GUI app via FFI |
