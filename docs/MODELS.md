# Translation models

Firefox Translations runs on the CPU. Select **On this PC** in **Translation mode** or beside any translation switch. The first use of a direction downloads its language packs. Directions without English use two packs and translate through English.

The language pickers include Chinese, Arabic and Hebrew. Firefox uses Simplified Chinese and separate English input and Chinese output vocabularies. Serbian translations use Latin script. The menu language stays independent.

Choose the encoding used by the server. UTF-8 can carry all these scripts. A legacy encoding may prevent sending a translation. The draft and hover panels use installed Windows fonts and Windows ICU for right-to-left layout. The game controls font coverage in native chat and dialogs.

## Letter case and punctuation

The shared translation pipeline carries the source's letter case into completed translations from any backend. For short, uniformly lowercase or uppercase Latin and Cyrillic phrases, it can preserve a lowercase first letter or an all-caps style. The same layer keeps the source's terminal marks on unambiguous phrases. A question ending in `??` keeps both marks, and a phrase without a terminal mark stays without one. The projection preserves words, spaces and color boundaries. Abbreviations, links and quoted endings keep their punctuation when the boundary is unclear. Mixed-case input and mappings that expand a letter keep the backend's casing. Typed fields keep their ordinary presentation.

## GPU benchmarks

The MADLAD-400 3B worker and CUDA tests remain available for development. The GPU mode required a 3.55 GB download with the runtime and at least 4 GiB of VRAM. On the 60-line Russian-to-English comparison it passed 51 lines versus 46 for Firefox. The difference fell to two lines on the 53-line subset. That result did not justify the setup and hardware costs for the player menu. Revisit this decision if a blinded comparison on independent server logs shows a substantial quality gain, including preservation of amounts and commands. See the [benchmark](../bench/GPU.md) and [hardware test instructions](BUILD.md).
