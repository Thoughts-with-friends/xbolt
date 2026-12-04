# Third-party notices

xbolt_plamo adapts code and data from
[plamo-translate-desktop](https://github.com/tanakh/plamo-translate-desktop)
by Hideyuki Tanaka, commit `3d69a11`, licensed MIT OR Apache-2.0. xbolt uses it
under the MIT license, reproduced below.

What was taken, and where it went:

| plamo-translate-desktop                         | xbolt_plamo        | What                                                                                     |
| ----------------------------------------------- | ------------------ | ---------------------------------------------------------------------------------------- |
| `crates/pfml`                                   | `src/prompt.rs`    | PFML3 special tokens, element order of the translation prompt, glossary elements         |
| `crates/engine/src/llama.rs`                    | `src/prompt.rs`    | Prompt as segments (special tokens vs. text tokenized without special-token parsing)     |
| `crates/engine/src/llama.rs`                    | `src/engine.rs`    | One worker owning model and context, greedy decoding until `<\|plamo:tag\|>`, thread counts |
| `crates/engine/src/discovery.rs`                | `src/catalog.rs`   | Finding PFN's `plamo-3-translate-<size>-GGUF` repositories through the Hugging Face API  |
| `crates/engine/src/models.rs`                   | `src/catalog.rs`   | The quantization quality table (itself from PFN's model cards), Q4_K_M as the default    |

The prompt format and the quality figures originally come from Preferred
Networks' model cards: `pfnet/plamo-3-translate-{0.8b,2b,8b,31b}` and their
`-GGUF` repositories on Hugging Face. The models themselves are not part of
xbolt; their own license applies when downloaded.

---

MIT License

Copyright (c) 2026 Hideyuki Tanaka

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
