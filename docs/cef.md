# CEF integration checkpoint

The CEF feature has an independent setting, "CEF interfaces", and uses
the existing translation model service. The tooltip explains that custom
launcher compatibility depends on its CEF implementation.

The common DOM component owns text-node identity, revisions, document
generation, bounded batches, retries, mutation observation and conditional
restoration. It excludes form controls, editing regions and invisible
nodes before transmission. It never writes HTML or input values.
The current implementation handles the main document and ordinary text
nodes. Nested frames, closed shadow roots, canvas text and text represented
only by images remain outside the verified coverage.

The in-process transport discovers CEF interfaces in loaded modules,
verifies the selected ABI without changing it and posts work to the CEF
UI thread. It supports the C API layouts verified with the installed
CEF 140 and 150 libraries. The hashes describe the actual interface layout.
Unknown ABIs leave the independent external transport available.
Late browser discovery scans IDs up to 8192 in bounded increments and
polls known browsers directly. At most 32 browser callbacks and documents
are retained for a process session. This is a practical limit, not a
claim that every possible CEF client is supported.

The external transport follows the native browser-name resolver and
ExecuteJs sender. Its local JsCall dispatcher receives the bridge's exact
method and forwards unrelated calls to the original handler. The transport
is identified by interfaces and code relationships. There are no server
names, addresses, phrase tables or launcher filename checks.

Both transports feed the same DOM message protocol and existing model
scheduler. CEF has its own admission lane alongside chat, history, GTA text and labels.
A reply is applied only to the same document generation, translation epoch,
node and source revision. Disabling CEF restores still-owned edits.
When the main document is replaced, older document messages are rejected.
Source text remains session-scoped.

## Verification

- The owner confirmed replacement in the actual external-host Arizona client
  using the earlier isolated ASI.
- The common DOM fixture passed capture, replacement, external change,
  stale reply rejection and restoration on the installed 140 and 150 DLLs.
- The integrated in-process adapter received a synthetic page source through
  the actual CEF UI-task and mailbox callback path on both DLLs.
- The initial callback-lifetime implementation crashed its isolated hosts.
  The bounded process-lifetime callback pool passed the repeated host check.
- Rust tests cover disabled/stale admission, duplicate messages and memory
  spanning regions with different protections.
- The owner confirmed automatic CEF translation working in the actual Arizona
  client with the integrated build AB1B9BA38021D2A0. Other launcher and
  server combinations still require independent in-game verification.
- The final integration checks passed 88 Rust tests and the DX9 preview,
  including settings-window dragging. Existing ignored tests were excluded.

## Bounded bootstrap installation

The first integrated Arizona run rejected the 4668-character bootstrap
with "parse deadline". Installation now uses ten independently parsed,
idempotent commands. The configured command-size test enforces at most
1024 bytes per command. Missing stages can be retried on the next pass.
No runtime eval or changes to host validation are used.

External-host pages first send an empty local handshake. Source text is
released only after the ASI acknowledges the same document and epoch.
CEF has a separate scheduler lane to prevent sustained label work from
starving browser requests.

The external renderer exposes cef.trigger for named local calls. An
isolated test with the installed cef_process.exe verified the actual
TriggerCefApiEvent message and argument types. The host prefixes the API
group "cef" when serializing the local call.
The native dispatcher receives that group followed by the method name.
The bridge matches both fields before consuming its message.

## Shared translation reuse

All surfaces use the active model service's answer cache. Entries are keyed
by the exact decoded model request and stay scoped to the model/direction.
Contextual or alignment requests retain their full input key.
The cache uses least-recently-used eviction, at most 1024 entries and a
1 MiB accounted budget for keys, values and entry metadata per active
service. Container allocation overhead remains bounded by the entry limit.
Results are kept only in RAM.

CEF may complete up to 16 ready cache hits per scheduler visit even while
an unrelated model request is busy. Reopening a document creates new node
identities, but does not require new inference for resident exact requests.
Misses still enter the same model admission path as other surfaces.
