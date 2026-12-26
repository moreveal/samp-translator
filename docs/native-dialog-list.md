# Arizona dialog investigation

The open Arizona game menu had an active SA-MP dialog. The local
dialog object was active with style 2. Its title was `Игровое меню`, and the
body contained the first three labels visible in the supplied capture.
The installed `samp.dll` matched the R3 method signatures checked against
the repository profiles.

## Native path

The following RVAs refer to the inspected `samp.dll` with SHA-256
`2F67BBEB54B9C82D16977CD0A16B8DEE7A254FFB2C020E39508AF7E2760BED58`.
Addresses are evidence for this build only.

- The registered RPC 61 handler at `0xF7B0` reads the dialog ID, style,
  title, buttons and compressed body, then calls `0x6F8C0`.
  The registration at `0x1214B` pairs the handler with the ID stored at
  `0xE5EF0` (the 32-bit value 61).
- The show function stores the body at dialog offset `0x34`, the title
  at `0x40` and the style at `0x2C`. For style 2 it calls `0x6F4A0`,
  which splits the body and adds list items through `0x8A0E0`.
- The list control at dialog offset `0x20` has render method `0x8E770`
  in its live virtual table. It calls `0x8C950`, which draws through the
  font virtual table. The existing translator hooks the small-text
  helper at `0x6AD70`, which this list path bypasses.
- The native dialog draw entry at `0x6F140` was already redirected to
  SAMPTranslator. The active dialog object contained the visible list
  text in CP1251. No player text was recorded.

The public Arizona example distinguishes packet 220 for CEF exchange
from RPC 61 for standard dialogs and RPC 62 for replies. The incoming
packet sequence for the captured menu was not recorded.

## Live rendering check

The development DXUT test ASI matched the installed file. The startup log
reported an active DXUT text hook. With the menu open, the active style 2
dialog still held the first visible label. Its list belonged to the panel
and had type 8. However, the visibility byte at list offset 4 was zero,
the item array at 0x14C was null and its count at 0x150 was zero.
The render method at 0x8E770 exits when that byte is zero. The visible
rows therefore require separate rendering evidence. The active dialog
establishes the source of the text only. The visible renderer is unknown.

## Translation approach

Extend native dialog rendering to cover DXUT list controls. Scope font
interception to the active dialog's controls, reuse the existing dialog
translation surface, and retain the original list items and indices.
Measure translated text before drawing and forward the original draw
when translation or layout is unavailable. Skip password input.
Check the control layout and font interface for each client profile.
The existing small-text path continues to cover its current callers.

## CEF

The portable CEF interface is `CefFrame::ExecuteJavaScript` or the
equivalent `cef_frame_t` callback. It requires a valid frame in the
CEF host and the appropriate CEF thread. Browser identifiers and
objects belong to that host. Arizona's separate `cef_host.exe` contains
`BrowserHandler::OnAfterCreated`, `OnPaint` and a JavaScript queue.
Its paint path handles pixels. The installed `libcef.dll` exports
`cef_browser_host_get_browser_by_identifier`, `cef_post_task` and
`cef_currently_on`. Access from the game process and DOM text for a
live CEF page were not verified.

Use the native path for native dialogs. For CEF, keep DOM observation
independent of server event schemas and validate host access per client.
Do not assume the same host transport on other clients. Revisit this
approach when a second client provides evidence of a shared transport.

## PepeLand comparison

The second installation at `D:\\PepeLand RP Game` contains a stock R3
`samp.dll` matching the repository's R3 digest. Its
`scripts/pears_cef_client.asi` contains the CEF C++ wrapper, including
browser and frame wrappers. The module's initialization code at RVA
`0x17FC0` loads `libcef.dll` and configures `cef_subprocess.exe`.
This differs from Arizona's separate `cef_host.exe` browser host.

The installed CEF versions are 140.1.14 for PepeLand and 150.0.14 for
Arizona. The `cef_emit` binding is present in the Pears module.
Its initialization checks the CEF API hash against the compiled wrapper.

Both installed CEF DLLs export `cef_post_task`, `cef_currently_on`,
`cef_api_hash` and `cef_browser_host_get_browser_by_identifier`.
The shared CEF frame API is a candidate for DOM access after obtaining
a browser in its owning process. The API hash and structure versions
must be checked for each installation. The local browser identifier
lookup cannot cross the Arizona host process boundary.

PepeLand was inspected on disk. A live PepeLand browser or DOM was not
observed. Its native dialog rendering and CEF integration still need
validation in a running client.

## References

- [CEF C API usage](https://github.com/chromiumembedded/cef/blob/master/docs/using_the_capi.md)
- [CEF frame API](https://cef-builds.spotifycdn.com/docs/stable.html?classCefFrame.html=)
- [Arizona dialog example](https://github.com/ScriptRoblox-ay9/NexaProject/blob/main/moonloader/lib/arizona-cef-dialogs.lua)

## Text prompt sizing

On the R3 fixture, Show measures the body at 0x6F98B and stores its extent
at +0x38. It adds 40 pixels to the width and calls 0x6EDB0 at 0x6FF0F.
Draw at 0x6F140 paints the panel before the prompt. Changing the string
inside the small font callback therefore arrives too late to resize it.

For MSGBOX, INPUT and PASSWORD, measure the current UTF-8 prompt before
Draw and reuse that result for the matching font call. Keep the original
width as a minimum. The native layout pass recenters the panel and moves
its controls without calling Show or reading the editor. If the translated
prompt exceeds the available width, keep the native prompt. This does
not resize captions, buttons or list columns. List controls have separate
item geometry and tab stops that this layout pass does not update.

Run client_layout against the four local DLL fixtures and check-preview.ps1
for DX9 measurement. On a private server, open /d0, /d1 and /d3 with a
short source and a longer translation. Toggle dialog translation and
verify centering, original width recovery and button hit areas. Keep a
draft in /d1 and leave /d3 empty. Repeat after replacing the dialog while
a result is pending. These game checks remain outstanding.
