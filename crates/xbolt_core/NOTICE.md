# Third-party notices

The files below were written from the source of
[xTranslator](https://github.com/MGuffin/xTranslator) by McGuffin, commit
`9aa38d6`, licensed under the Mozilla Public License 2.0
([`LICENSES/LICENSE-MPL-2.0`](../../LICENSES/LICENSE-MPL-2.0)). The MPL-2.0
covers each such file, not the crate: they stay under the MPL-2.0, and the
rest of the crate is MIT OR Apache-2.0. Their source is in this repository:
<https://github.com/Thoughts-with-friends/xbolt>.

| File                                 | From xTranslator                          | What                                                     |
| ------------------------------------ | ----------------------------------------- | -------------------------------------------------------- |
| `src/dict/sst.rs`                    | `TESVT_SSTFunc.pas`, `TESVT_Typedef.pas`  | The `.sst` dictionary format, versions 1 to 8            |
| `src/dict/cache.rs`                  | `TESVT_SSTFunc.pas`, `TESVT_Const.pas`    | The vocabulary cache format (`SST2`)                     |
| `src/dict/xml.rs`                    | `TESVT_SSTFunc.pas`                       | The XML dictionary format (`SSTXMLRessources`)           |
| `src/papyrus_no_translation.rs`      | `Data/SkyrimSE/pexNoTransProc.txt`        | Papyrus functions whose string arguments are not text    |
