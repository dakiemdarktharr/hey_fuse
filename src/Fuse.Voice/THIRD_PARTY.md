# Third-party code and models used by Fuse.Voice

## Code
| What | License |
|---|---|
| `Supertonic.cs`, adapted from https://github.com/supertone-inc/supertonic | MIT (notice below) |
| NuGet `Whisper.net`, `Whisper.net.Runtime` 1.9.1 (includes whisper.cpp) | MIT |
| NuGet `Microsoft.ML.OnnxRuntime` 1.32.0 | MIT |
| NuGet `NAudio.WinMM` 2.2.1 | MIT |

## Models
Downloaded from the publisher when the user turns voice on; never committed or redistributed by this repository.

- Whisper small and tiny (`ggerganov/whisper.cpp`, OpenAI Whisper weights): MIT.
- Supertonic 3 (`Supertone/supertonic-3`): BigScience Open RAIL-M. Commercial use is allowed; Attachment A forbids
  some uses (among them undisclosed machine-generated content, impersonation, medical advice). It is not an
  open-source license. The license file is downloaded next to the weights.

| File | Bytes | SHA-256 | URL |
|---|---|---|---|
| `ggml-small.bin` | 487601967 | `1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b` | https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.bin |
| `ggml-tiny.bin` | 77691713 | `be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21` | https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-tiny.bin |
| `LICENSE` | 15007 | `0d944a9110fed9a9602d60e0423a272903e7bd21ab060490774efc77c2275e9f` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/LICENSE |
| `onnx/duration_predictor.onnx` | 3700147 | `c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/duration_predictor.onnx |
| `onnx/text_encoder.onnx` | 36416150 | `c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/text_encoder.onnx |
| `onnx/tts.json` | 8253 | `42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/tts.json |
| `onnx/unicode_indexer.json` | 277676 | `9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/unicode_indexer.json |
| `onnx/vector_estimator.onnx` | 256534781 | `883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vector_estimator.onnx |
| `onnx/vocoder.onnx` | 101424195 | `085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vocoder.onnx |
| `voice_styles/F1.json` | 292046 | `bbdec6ee00231c2c742ad05483df5334cab3b52fda3ba38e6a07059c4563dbc2` | https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/F1.json |

## Supertonic sample code license

```
MIT License

Copyright (c) 2025 Supertone Inc.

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
```
