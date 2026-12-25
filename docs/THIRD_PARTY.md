# Third-party software and assets

CommaDock is independent of the original providers and is not affiliated with Mozilla,
Microsoft, Hugging Face, Longbridge or Zed. The project's own license cannot relicense
third-party software or model weights. This inventory covers the principal dependencies,
not every transitive crate in the lockfiles.

| Component | Version / source | Upstream license |
| --- | --- | --- |
| GPUI Kit, GPUI Base, GPUI Component, GPUI Kit Assets | 1.0.0; https://github.com/longbridge/gpui-kit | Apache-2.0; separate icon notices |
| GPUI | 0.3.0; https://github.com/zed-industries/gpui | Apache-2.0 |
| fxtranslate | 0.5.0; https://docs.rs/crate/fxtranslate/0.5.0 | MPL-2.0 |
| Spellbook | 0.4.2; https://github.com/helix-editor/spellbook | MPL-2.0 |
| Hunspell dictionaries | https://github.com/wooorm/dictionaries — dictionary-ru 3.0.0 and dictionary-en 4.0.0 | BSD-3-Clause (RU), MIT and BSD (EN); notices in `models/spelling/{ru,en}/license` |
| ort | 2.0.0-rc.10; https://github.com/pykeio/ort | MIT OR Apache-2.0 |
| tokenizers | 0.21.4; https://github.com/huggingface/tokenizers | Apache-2.0 |
| ONNX Runtime CPU x64 | https://github.com/microsoft/onnxruntime/releases/tag/v1.22.0 | MIT, with separate third-party notices |
| RUPunct small | https://huggingface.co/RUPunct/RUPunct_small | MIT (model card) |
| RUPunct INT8 export | https://huggingface.co/ekhodzitsky/rupunct-small-onnx | MIT (model card) |
| Edge-Punct-Casing | https://github.com/frankyoujian/Edge-Punct-Casing | Apache-2.0 |
| English INT8 packaging | https://github.com/k2-fsa/sherpa-onnx/releases/tag/punctuation-models; individual files from https://huggingface.co/akm9191/sherpa-onnx-online-punct-en-int8 | Apache-2.0 |
| Firefox Translations weights and vocabulary | version 3.1, base-memory, official Mozilla Remote Settings; https://github.com/mozilla/translations | MPL-2.0 |
| Lucide icons (including Feather-derived icons) | copied from GPUI Kit Assets 1.0.0; https://lucide.dev/license/ | ISC / MIT; exact notice in [licenses/Lucide.txt](licenses/Lucide.txt) |

Mozilla explicitly confirmed the license of generation-3 weights in [issue #1434](https://github.com/mozilla/translations/issues/1434),
and documented it in the upstream README. The locked model record IDs, artifact URLs,
sizes and SHA-256 values are in [scripts/assets.lock.json](../scripts/assets.lock.json).
The Hugging Face URLs refer to upstream main branches, but exact bytes are pinned; the
installer rejects changes instead of silently adopting new models.

## Distribution

The source repository contains no downloaded model weights, runtime DLLs,
or builds. The explicit setup script retrieves assets directly from the upstream sources.
Keep all embedded or copied icon licenses with the source distribution. For ONNX Runtime,
the official ZIP contains both LICENSE and ThirdPartyNotices.txt; setup retains them.

The public Windows setup downloads the three RUPunct model files from a pinned original-source Hugging Face revision and validates SHA-256; it does not redistribute those files. Other model and runtime payloads retain the relevant upstream notices. The setup includes the complete collected Windows dependency notice inventory, exact MPL source archives, and corresponding application source. SeaHash 4.1.0 declares MIT in the official published crate metadata; its original source archive and author metadata are retained, but a separate copyright line was not recoverable. This is disclosed, not substituted with invented attribution.

Before distributing a compiled portable ZIP: review the complete resolved Windows dependency
graph, preserve required license texts and attribution, provide MPL-covered source availability
(including the corresponding fxtranslate source and any local modifications), and review any
additional obligations for model redistribution. The current list is not a legal opinion and
does not by itself clear a binary release. ONNX Runtime 1.22.0 is a historical pinned version;
check security advisories before publishing a release. The original application code is licensed under MIT; upstream components retain their respective licenses.
