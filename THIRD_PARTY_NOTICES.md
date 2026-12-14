# Third-party notices

Fuse builds on ideas and code from these projects, and ships or downloads the components below. Licences are as stated by each source; the full MIT text is repeated where a component is MIT-licensed and shipped.

Nothing here is a licence grant from this repository. Claude Code and the Codex app are not included; Fuse uses the copies you install and sign in to.

## Original ideas and code

### Clicky
https://github.com/farzaa/clicky

```
MIT License

Copyright (c) 2026 Farza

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

### Buddy
https://github.com/yxshv/buddy

```
MIT License

Copyright (c) 2026 yxshv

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

## Shipped in the Windows release (Fuse folder)

### .NET 10 runtime (self-contained)
Source: https://github.com/dotnet/runtime. Licence: MIT (`LICENSE.TXT` in the runtime package). The runtime package also carries its own notices (ICU, zlib-ng, OpenTelemetry, Apache-2.0 components and others) in `THIRD-PARTY-NOTICES.TXT`; those notices ship with the runtime and are not restated here. Licence files read: `microsoft.netcore.app.runtime.win-x64` 10.0.16 (`LICENSE.TXT`, `THIRD-PARTY-NOTICES.TXT`), `microsoft.windowsdesktop.app.runtime.win-x64` (`LICENSE`), `microsoft.aspnetcore.app.runtime.win-x64` (`LICENSE.txt`, `THIRD-PARTY-NOTICES.TXT`).

Redistribution: yes. Commercial use: yes.

### Windows desktop and WinRT projections
Includes `WinRT.Runtime.dll`, `Microsoft.Windows.SDK.NET.dll`, and the UIAutomation, PresentationFramework and WindowsBase assemblies from the .NET Windows desktop runtime.

- `WinRT.Runtime` (CsWinRT): MIT. Source: https://github.com/microsoft/CsWinRT (LICENSE read).
- `Microsoft.Windows.SDK.NET` (Windows SDK projections): **Microsoft Software License Terms for the Windows SDK**, https://aka.ms/WinSDKLicenseURL. Read in part only (the first part of the RTF, by a summarising reader). **Not verified.** Its distribution clause refers to a REDIST.TXT list; check that these files are on it before a public release. Status: needs owner review.
- Windows desktop runtime assemblies: MIT, see the .NET runtime entry.

### ONNX Runtime
`Microsoft.ML.OnnxRuntime` 1.32.0 and `onnxruntime.dll`. Source: https://github.com/microsoft/onnxruntime. Licence: MIT (`LICENSE` in the package, read).

```
MIT License

Copyright (c) Microsoft Corporation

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

### Whisper.net and Whisper.net.Runtime
`Whisper.net` 1.9.1 and `Whisper.net.Runtime` 1.9.1. Source: https://github.com/sandrohanea/whisper.net. Licence: MIT (read).

```
MIT License

Copyright (c) 2024 sandrohanea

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

### whisper.cpp
The native library inside `Whisper.net.Runtime`. Source: https://github.com/ggml-org/whisper.cpp. Licence: MIT (read in this session, copyright line as shown by the source at the time of reading: "Copyright (c) 2023-2026 The ggml authors"; confirm it at the source before release).

```
MIT License

Copyright (c) 2023-2026 The ggml authors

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

### NAudio
`NAudio.Core` 2.2.1 and `NAudio.WinMM` 2.2.1. Source: https://github.com/naudio/NAudio. Licence: MIT (package metadata read).

```
MIT License

Copyright (c) Mark Heath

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

### Microsoft.Extensions.AI.Abstractions
10.2.0. Source: https://dot.net/. Licence: MIT (package metadata read).

```
MIT License

Copyright (c) Microsoft Corporation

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

### Supertonic sample code (adapted in `Fuse.Voice`)
Source: https://github.com/supertone-inc/supertonic. Licence: MIT, copyright line below (from `src/Fuse.Voice/THIRD_PARTY.md`).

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

## Downloaded by the app (not in the release zip)

Downloaded from the publisher when the user turns voice on. Their SHA-256 and URLs are in `src/Fuse.Voice/THIRD_PARTY.md`.

### Whisper models (`ggml-small.bin`, `ggml-tiny.bin`)
Source: https://huggingface.co/ggerganov/whisper.cpp. Built from OpenAI's Whisper weights. Licence: MIT, as stated in `src/Fuse.Voice/THIRD_PARTY.md`.

### Supertonic 3 models (speech synthesis, voice F1 and the ONNX files)
Source: https://huggingface.co/Supertone/supertonic-3. Licence: **BigScience Open RAIL-M** (not an open-source licence). The licence file is downloaded next to the weights; a copy read in this session starts "BigScience Open RAIL-M License, dated August 18, 2022".

- Commercial use is allowed under the licence. Attachment A forbids some uses, including undisclosed machine-generated content, impersonation, and medical advice. **Attachment A was not read in full in this session.** Owner to review before public release, and decide how end users are told about these terms.
- Fuse does not redistribute the weights; the app fetches them.

## Figma plugin

### @noble/hashes 2.5.0
Embedded in `plugins/figma/ui.html`. Source: https://github.com/paulmillr/noble-hashes. Author: Paul Miller. Licence: MIT. **The licence text was not opened at source in this session; confirm before release.** Its copyright line and MIT text go here once confirmed.

## Not shipped
Test packages (xUnit, Microsoft.NET.Test.Sdk and others) are used only by the test projects and are not in the release. No fonts are bundled.
