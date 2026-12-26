# Hey Fuse

Move things on a web page by hand, then let your AI change the code. Fuse sits at the edge of your Windows screen: click it, and the page in front of you comes apart into pieces you can drag.

> **Version 1.0 does one thing: Adjust page.** More functions come one at a time in later versions. If you used 0.5, its questions, reviews, voice and app editing are not in 1.0.

## Getting started

1. Download `Fuse-win-Setup.exe` from [Releases](https://github.com/dakiemdarktharr/hey_fuse/releases) and run it. Fuse is not code-signed yet, so Windows SmartScreen may warn: click **More info**, then **Run anyway**, only for the file from this page.
2. Open a web page in your browser, then click Fuse at the top of the screen. Or hold **Ctrl + Win + Alt** and let go.
3. Drag, resize, recolour or remove what is on the page. Circle a spot to write a note.
4. Copy, and paste into the AI that writes your code. It gets a picture with your notes on it and a list of the changes.
5. When your AI is done, open Adjust page on the same page again. Fuse shows what is still not right.

The island shows the time. Drag it to any edge of the screen; it stays there.

## Requirements

- Windows 10 (2004) or later. No account and no AI subscription: Fuse itself asks no AI.
- A page or app that tells Windows what is on it. Browsers such as Chrome and Edge do; some apps don't, and Fuse says so.

## Build

Needs the .NET 10 SDK.

```powershell
tools\dev.ps1 test Fuse.slnx
```

To build the installer. `-Edition Launch` is the public Fuse; without it you get the full one, with the functions still being tried:

```powershell
tools\release.ps1 1.0.0 -Edition Launch
```

## Privacy

Fuse looks at a window only when you call it. The picture stays on your PC until you paste it somewhere. Fuse checks GitHub for updates and sends anonymous usage stats (never pictures, screen text or notes); turn the stats off in Settings. [PRIVACY.md](PRIVACY.md) has the details.

## Credits

Inspired by and building on [Clicky](https://github.com/farzaa/clicky) by Farza and [Buddy](https://github.com/yxshv/buddy) by yxshv, both MIT. Other components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
