# samp-text

A Rust library for lossless decoding and structured SA-MP text. It runs without a game client, translation engine or network access.

Keep the original bytes until Document::new succeeds. Changing a code page decodes those bytes again. Store colors, tabs, line breaks, protected names, numbers and commands separately from natural language. Use graphemes on visible text for layout. Exclude commands and private input before translation. The adapter supplies the byte limit for encode_chat.

## Tests

    cargo test --locked -p samp-text --target i686-pc-windows-msvc
    cargo test --locked -p samp-text --target x86_64-pc-windows-msvc

## Fixture provenance

[Pears, efb8530](https://github.com/moreveal/pears/tree/efb85309929dc2185322628640d7f5dcb36db882/gamemodes) supplies Pawn templates. The fixtures pair Git UTF-8 bytes with CP1251 checkout bytes produced by git cat-file --filters at the same revision. They contain synthetic values, without captured player traffic.

| Fixture | File under gamemodes | Lines | Values |
| --- | --- | --- | --- |
| skills | source/ability.pwn | 146–150 | First five templates joined with LF and TAB, 3, 125, Expert |
| chat | pears.pwn | 11356 | X2 Exp and /stats |
| bubble | pears.pwn | 12653 | Kim_01 |
| market | pears.pwn | 13870 | Unchanged |

Separate cases cover Korean, compound graphemes and generated data.
