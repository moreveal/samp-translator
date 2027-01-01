# CEF integration checkpoint

The CEF feature has an independent setting, "CEF interfaces", and uses
the existing translation model service. The tooltip explains that custom
launcher compatibility depends on its CEF implementation.

The common DOM component owns text-node identity, revisions, document
generation, bounded batches, retries, mutation observation and conditional
restoration. Visible text, search, email, URL, telephone, number and textarea
controls expose only their placeholder attribute. Password fields, password
and one-time-code autocomplete hints, editable regions and hidden nodes
are excluded. The bridge never reads or writes input values. A placeholder
update invalidates an earlier reply. Disable restores only owned changes.
Both transports discover nested iframe and frame documents on each
one-second sweep. They share the top-level bridge and node ID space.
Only documents accessible via contentDocument participate. A detached
or navigated frame cannot receive stale replies. The traversal covers up
to 32 documents per browser including the main document. The internal
mailbox is excluded. Cross-origin or sandbox-restricted documents, shadow
roots, canvas text and images remain outside this path.

Pages can replace a label on every timer tick. While a request is pending,
replacement nodes in the same frame can share it for up to five seconds
if their source text matches exactly. The bridge tracks up to 256 such
requests and checks each target's revision, source and visibility before
applying the result. A new node can still receive the answer after the
original node disappears.

The top-level document and its accessible frames share up to 256 exact
final answers per translation epoch. Each source and answer together
must fit in 2048 UTF-16 code units to enter this cache. Restoring the
same source or recreating a label can reuse its answer immediately.
Writes are limited to 128 per 16 ms to bound feedback from page scripts.
Disabling translation, changing the epoch or navigating the top-level
document discards this cache. A successful manual retry refreshes the
browser epoch so a previous answer cannot mask the correction.

A CSS transition can reveal a label without any DOM mutation. The bridge
briefly rechecks up to 128 nodes with known answers, at most 16 times per
hidden interval. It retains a reply to a previously visible label if its
source, revision and frame still match. Only a visible node can receive a
write. Persistently hidden nodes fall back to the one-second sweep.

Run `python tests/check-cef-frames.py` from the repository root with Chrome
installed to exercise both simulated transports. The fixture checks one
request across 14 replacements before the first reply and one request
including the initial translation across six subsequent redraws. It counts
bridge requests. A second check reveals a cached label and a label hidden
during its reply through a stylesheet change. Both must appear within
80 ms of visibility in the virtual clock without another request. A changed
source and a detached frame must reject a stale reply. Model execution
and live client rendering require separate checks.

Both transports start with the first complete module list, normally one
second after the chat adapter starts. The external adapter checks for a
unique callback pair and browser resolver once. Only the resolver owner's
image is copied. A failed allocation leaves the in-process API independent.
If the browser library loads late, the in-process adapter repeats the export
lookup after increasing delays. It stops searching after seven attempts
over about one minute. After attachment, a deferred UI task retries with
a delay capped at two seconds.

The in-process adapter requires a single provider of the browser lookup
and UI task exports. It retains the provider and revalidates both entry
points. It never requests, selects or filters a CEF version or API hash.
On the UI thread it checks the readable prefix and executable methods
needed for each operation, then verifies that the browser reports the
requested identifier. Appending methods to a table is compatible. A
short table, missing method or mismatched identifier stops that operation.
A future incompatible change to a method's meaning or calling convention
still requires investigation. Look for `UI task accepted`, `browser and
main frame verified` and `document bridge active` in `startup.log`.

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
Node identities and bridge messages remain session-scoped. The shared
[translation cache](CACHE.md) can retain eligible original queries and
translations across launches when saving is enabled for the server.

## Verification

- The x86 test `image_allocation_failure_is_recoverable` reserves address
  ranges in an isolated process without committing them. It checks that
  the 89,407,488-byte request observed in build E30AD00FFBC3BF4A can
  fail without terminating the process. Check the missing-host and owner
  selection tests separately. On a client without CEF, verify one startup
  result for an unchanged discovery state. Changing windows must not
  restart discovery.
- The owner confirmed replacement in the actual external-host Arizona client
  using the earlier isolated ASI.
- The common DOM fixture passed capture, replacement, external change,
  stale reply rejection and restoration on the installed 140 and 150 DLLs.
- The integrated in-process adapter received a synthetic page source through
  the actual CEF UI-task and mailbox callback path on both DLLs.
- With the capability-based adapter, isolated x86 hosts using the local
  150 and 154 libraries received a synthetic document, applied a test
  reply, restored the source on disable and excluded the password value
  from requests. These tests use a private local page and a controlled
  reply. They do not establish launcher UI coverage.
- The initial callback-lifetime implementation crashed its isolated hosts.
  The bounded process-lifetime callback pool passed the repeated host check.
- Rust tests cover disabled/stale admission, duplicate messages and memory
  spanning regions with different protections.
- The owner confirmed automatic CEF translation working in the actual Arizona
  client with the integrated build AB1B9BA38021D2A0. Other launcher and
  server combinations still require independent in-game verification.
- The owner confirmed the translated player menu on Advance with build
  B69FFD816FE8. The subsequent visibility fix was tested separately in
  Chrome and isolated x86 hosts using CEF 150 and 154. In the local hosts,
  a recreated label took 16–18 ms to update after its opacity changed.
  The test used a prepared answer. Actual in-game latency remains unmeasured.

## Bounded bootstrap installation

The first integrated Arizona run rejected the 4668-character bootstrap
with "parse deadline". External installation uses independently parsed,
idempotent commands. The configured command-size test enforces at most
1024 bytes per command. Missing stages can be retried on the next pass.
No runtime eval or changes to host validation are used.

In-process CEF installs the same script in one UI poll. Both transports
prioritize ready replies over periodic installation. In-process messages
carry up to 32 nodes per batch. A mailbox acknowledgement releases the
next batch immediately for scheduling. External requests retain the
eight-node limit. Document, revision and epoch checks apply per reply.
A bootstrap can remove the previous mailbox while the UI thread still
sees its frame. Skip the mailbox lookup on that poll. A missing read
callback triggers a retry after ten mailbox polls. The callback remains
bound to its browser until every outstanding read has returned. A page
that removes the mailbox triggers recreation on the next sweep.
The Chromium fixture simulates ready answers to isolate transport time.
Its timings exclude actual inference, the game and native thread scheduling.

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
This service cache stays in RAM. The per-server cache has separate
retention, validation and storage limits.

CEF checks every pending revision on each scheduler visit. Ready hits
can complete while an unrelated model request is busy. Reopening a
document creates new node identities. Resident exact requests can reuse
their validated answers. Misses enter the normal model admission path.
