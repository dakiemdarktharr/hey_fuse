# Hey Fuse

An AI design buddy for Windows. Hold a key, circle part of your screen, and Fuse suggests layouts and palettes, points out design flaws, and can make the change in PowerPoint, Blender or Figma after you approve it.

> **Status: early development.** Fuse runs end to end, but most features have only been tried on test files, not on real screens or real apps. See "Not tried yet" in the guides.

## Getting started

1. Download `Fuse-win-Setup.exe` from [Releases](https://github.com/dakiemdarktharr/hey_fuse/releases) and run it. Fuse is not code-signed yet, so Windows SmartScreen may warn: click **More info**, then **Run anyway**, only for the file from this page.
2. On first launch Fuse connects Claude Code for you: **Install** runs Anthropic's official installer, then you sign in in the browser. A paid Claude plan (Pro or Max) is needed.
3. A short practice on a sample poster shows how to call Fuse and circle.
4. Call Fuse by holding **Ctrl + Win + Alt**, the **Menu** key, or one key you pick in Settings. Type in the box to see every command.

Full steps in Vietnamese and English: [docs/getting-started.md](docs/getting-started.md).

## Guides

- [User guide (Tiếng Việt)](docs/guide.vi.md)
- [User guide (English)](docs/guide.en.md)

## Requirements

- Windows 10 (2004) or later
- A paid Claude plan. Fuse installs and signs in [Claude Code](https://claude.com/claude-code) for you and uses your account; it does not use an API key.
- Optional, for pictures: the Codex app, signed in with your ChatGPT account.
- Optional: PowerPoint, Blender 5.0 or newer, or the Figma desktop app, for direct edits.

## Build

Needs the .NET 10 SDK.

```powershell
tools\dev.ps1 test Fuse.slnx
```

To build the release folder and zip:

```powershell
tools\release.ps1 0.1.0
```

## Privacy

Fuse looks at your screen only when you call it, and keeps no screenshots unless you turn that on. What it captures is sent to Claude Code. Pictures are made through Codex. Voice recognition and speech run on your PC. [PRIVACY.md](PRIVACY.md) lists exactly what leaves your PC, what stays, and how to delete it. During the Beta, Fuse sends anonymous usage stats (never pictures, screen text or questions); turn them off in Settings.

## Credits

Inspired by and building on [Clicky](https://github.com/farzaa/clicky) by Farza and [Buddy](https://github.com/yxshv/buddy) by yxshv, both MIT. Other components are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
