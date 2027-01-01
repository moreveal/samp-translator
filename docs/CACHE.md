# Translation cache

The session still owns the immediate display cache and the validated model answers. Closing a server connection drops both. A separate cache can remember frequently used incoming answers for later launches. The **Translation cache** link under **Incoming translation** opens a page that controls saving for the connected server. Turning it off leaves the saved files in place. Both clear actions require confirmation and preserve the switch, dictionary, language packs and connections.

## What survives a restart

1. A confirmed answer earns an observation. A candidate stores a digest, time, count and random process marker. It holds no answer text.
2. Three independent observations separated by at least ten seconds each, or another observation in a different game process, promote the current validated answer. A message seen once per launch normally saves a translation request starting on the third launch.
3. Candidates expire after seven days and saved answers after sixty days without use. Loaded partitions discard expired entries. Eviction favors recent and frequent results. Each partition limits candidate count so a flood of unique chat messages cannot fill the entire cache.

Repeated draws, polling and reopening a file within one process do not establish another launch. A bounded session filter suppresses redraws. Its collisions can defer admission but cannot select an answer. Fresh chat deliveries and dialog changes can renew observations. Structural guesses and model alignment hypotheses stay in the current session.

The lookup uses the canonical server endpoint and the actual translation route. The route fingerprint includes the language pair, backend revision, provider, endpoint and model, or local model identifiers and decoder selection. A local fallback uses its own fingerprint. Account keys, connection slots and public plugin versions are absent. Change the appropriate fingerprint version when a prompt or decoder changes translation semantics. Change the binary format version for incompatible records.

The query preserves the model's actual text and style boundaries. A local independent phrase can be shared across surfaces. LLM answers also depend on the surface, field role, column and available context. Dialog headings scope individual cells. A window without headings uses an exact window digest. A cached heading still accompanies missing cells as a reference. LLM chat requires the same original history digest. This conservative rule can miss repeated phrases when surrounding messages differ.

The pipeline owns segmentation. A terminal numeric field separated from its label can use a cached label with the current number. A number inside a model phrase remains part of its key. Rendering applies the current document's styles, control sequences, formatting and presentation rules. Restored answers pass the worker response validator again. Failed requests, drafts, editor submissions, protected echoes, password fields, dictionary operations and provisional stream events are ineligible. Only a final accepted server response can admit a streamed translation. Dictionary observation still runs independently.

## Resource limits and recovery

The session starts a local I/O thread only for an identified server. It partitions the server's keys across 16 files, each with a 2 MiB entry budget including estimated overhead. The 32 MiB logical budget is independent of native field length limits. Combined disk usage targets 256 MiB across servers. After writes, the oldest inactive server partitions are evicted first.

The background thread opens one partition at a time. The session keeps a sorted digest index, up to 128 KiB of hot answers per partition and a separate 1 MiB bounded cache for cold reads. These budgets exclude allocator overhead, the index and temporary buffers. The worker limits pending changes to about 1 MiB. A cold read or initial load can defer a query by up to 40 ms plus session scheduling time. At timeout the normal translation path takes over. The renderer never waits on disk I/O. Backpressure may drop cache observations.

Snapshots use a versioned binary format with a checksum, bounded zlib compression and Windows user-scoped DPAPI protection bound to the server and partition. The storage root is `%LOCALAPPDATA%/SAMPTranslator/v1/servers/<ip_port>/cache`. Source keys are hashes. Translations can still contain personal information. The cache writes a temporary file before replacing the previous snapshot. It checkpoints after the first two seconds of changes, approximately every thirty seconds thereafter and on orderly disconnect. Abrupt termination can lose the latest changes. Simultaneous game processes can replace each other's newest snapshot.

Corrupt data becomes a miss for the affected partition. A later successful write can heal it. An I/O error leaves the regular translator available. Disabling storage stops reads and discards queued changes. Clearing advances the session generation so delayed replies cannot restore the cleared entries. For rollback, turn off saving and clear the files from the menu. Revisit the partition strategy if profiling shows frequent cold read timeouts, excessive write amplification or pressure in the 32-bit process.

The release test `large_answers_fill_and_reopen_all_partitions` writes 4,800 distinct synthetic answers of 8,000 bytes each to an isolated server. It checks eviction in every partition, reopens all files and verifies that the latest values survive. The log reports size and reload time. Neither the record count nor the compression ratio predicts the capacity for a particular server's dialogs. Native input limits still apply.

See the [regression checklist](REGRESSION.md) for the automated and private-client checks.
