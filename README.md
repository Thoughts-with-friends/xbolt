# xbolt

A translation tool for Bethesda game mods, in the spirit of xTranslator.

- Plugins (`.esp`, `.esm`, `.esl`), string tables, MCM `.txt`, and Papyrus `.psc` / `.pex`
- Dictionaries:
  - xTranslator `.sst` / `.xml` and its vocabulary caches
  - ESP-ESM Translator `.eet`
- Translation:
  - LLMs (OpenAI-compatible, Anthropic)
  - DeepL and Google
  - PLaMo 3 Translate, run locally (feature `plamo`; release builds for Windows)
- Game modes: Skyrim LE/SE, Fallout 4/76/NV, Starfield, Morrowind, Oblivion

## Build

```sh
cargo run --release                     # the GUI
cargo run --release --features plamo    # with PLaMo 3 (needs CMake, a C++ compiler and libclang)
```

`plamo-vulkan` and `plamo-cuda` build llama.cpp with a GPU backend. See
[NOTES.md](NOTES.md) for build details and background.

## License

MIT OR Apache-2.0 ([LICENSES](LICENSES)), except a few files written from
[xTranslator](https://github.com/MGuffin/xTranslator)'s source, which are under
the MPL-2.0. Parts adapted from other projects are listed in
[NOTES.md](NOTES.md) and their `NOTICE.md` files.
