# Hey Fuse

An AI design buddy for Windows. Hold a key, circle something on your screen, and Fuse suggests layouts and palettes and points out design flaws.

> **Status: early development.** The project skeleton and module contracts are in place. No feature works yet.

## What it will do

- **Hold Ctrl, then Win, then Alt** (or hold the Menu key) and your cursor lights up.
- **Circle an area** for layout ideas, color palettes and highlighted design flaws. An unfinished circle cancels.
- **Circle most of the screen** to get a copy you can annotate and rearrange into a reference.
- **Ask** by typing, or by voice with local speech models if you turn voice on.
- **Edit** PowerPoint directly after you approve the plan, with one-click undo. Figma, Blender and Canva support is being explored.

Vietnamese and English.

## Requirements

- Windows 10 (2004) or later
- [Claude Code](https://claude.com/claude-code), signed in
- Optional: an OpenAI API key for image generation (copy `.env.example` to `.env.local`)

## Build

Needs the .NET 10 SDK.

```powershell
dotnet test Fuse.slnx
```

## Privacy

Fuse is designed to look at your screen only when you call it, and to keep no screenshots unless you turn that on. What it captures is sent to Claude, and to OpenAI if you ask for a generated image.

## Credits

Inspired by and building on [Clicky](https://github.com/farzaa/clicky) by Farza and [Buddy](https://github.com/yxshv/buddy) by yxshv, both MIT. See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
