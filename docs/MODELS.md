# Translation models

Fast uses Firefox Translations on the CPU. Quality uses MADLAD-400 3B on NVIDIA hardware. See the [measured results](../bench/GPU.md).

Both translation pickers include Chinese, Arabic and Hebrew. Fast uses Simplified Chinese and separate English input and Chinese output vocabularies. Both modes show Serbian translations in Latin script. The menu language stays independent.

Choose the encoding used by the server. UTF-8 can carry all these scripts. A legacy encoding may prevent sending a translation. The draft and hover panels use installed Windows fonts and Windows ICU for right-to-left layout. The game controls font coverage in native chat and dialogs.

Open Translation mode and select a card. Hover for the engine and version. On small screens the selector occupies the settings area. On wider screens it opens to the right.

![Downloading a GPU model](setup.png)

Downloads continue after closing settings. Pause keeps partial files for resuming. Select Fast to cancel. Changing languages can restart the worker. Installed files are reused.

The Rust manager in crates/asi/src/runtime/accelerator.rs coordinates the worker. The manifest in crates/worker/gpu/files.txt pins downloads and checksums. The worker uses local runtime libraries, without changing the system driver. An installed model can still take time to verify on a hard drive.

The panel starts with a reference latency and then shows a rolling median. The GPU mode needs a compatible NVIDIA driver. If startup fails, the CPU route still needs its own language files. Before release, test a cold install, loss of connectivity, insufficient disk space, an incompatible driver and shutdown during loading.
