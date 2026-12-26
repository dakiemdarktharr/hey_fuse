# Hey Fuse: user guide (English)

> This guide is for version 0.5 and the full build. Fuse 1.0 has only Adjust page: see the [README](../README.md).

Status: early development. Fuse runs end to end, but most of it has only been tried on test files. See "Not tried yet" at the end.

## First start
1. Open Fuse. It asks for a language (Tiếng Việt or English). You can change it later in Settings.
2. Fuse lives in the tray, the icon by the clock. Right-click it for Settings, Connect Figma, Connect Blender and Quit. Double-click opens Settings.
3. Fuse needs Claude Code, installed and signed in. Pictures need the Codex app, signed in with your ChatGPT account. Fuse does not use an OpenAI API key.

## Calling Fuse
- **Hold Ctrl, then Win, then Alt**, in that order. Keep all three held. Your cursor lights up while you hold them. Release to finish.
- Or **hold the Menu key**. A quick tap of the Menu key still opens the normal right-click menu.
- While you hold the keys:
  - **Speak** to ask. Voice needs Voice turned on in Settings.
  - **Circle** an area with the left mouse button. You get palette and layout ideas and highlighted design flaws. A circle that does not close cancels.
  - Circle about 60% of the screen or more to open the **reference board**: move, cut out, delete, draw and note on a frozen copy of the screen, then press "Use this". Fuse plans the edits that make your file match it.
- Left-button drawing while the keys are held only draws. It does not click in the app underneath.
- Hold, release without circling, and a small text box opens next to the cursor. Type your question there. Ask how to do something, such as "show me how to add a shadow", and Fuse points at each step on your screen.
- Fuse does not hear "Hey Fuse" unless voice is on.

## The menu
Three entries, also reachable by keys 1, 2, 3 and the arrow keys with Enter:
- **Adjust page** (1): the web page or window in front becomes parts you drag, resize, recolour and write notes on, then copy to another AI.
- **Ask** (2): type a question, or pick a command: review the window, circle an area, make a page.
- **Terminology** (3): 100 UI, UX and motion terms, each with a clip of it in action.

## Editing your file
- For PowerPoint, Blender and Figma, Fuse reads the open file, lists each step it wants to take and waits for one approval for the whole plan.
- After a review, the **"Fix N problems"** button is itself the approval, so Fuse starts at once. It still asks if the file has changed since the review, or if it has to delete something, add a slide, go to another slide or change a slide's layout.
- Fuse applies the steps one by one. **Esc** stops it. One **Undo** button reverses the whole run.
- Undo refuses if you changed the file after Fuse did. Then use Ctrl+Z yourself.
- Canva is not supported yet.

### PowerPoint
Edits the open presentation directly. WPS is not supported. Charts and SmartArt text cannot be changed, and whole tables or groups cannot be recoloured.

### Blender
Edits the open scene in Object Mode through the Fuse Bridge add-on. Fuse refuses objects with animation, objects from another file, and materials with textures or custom nodes. Keep one Blender window open.

### Figma
Works through the Fuse Bridge plugin in the **Figma desktop app** (the browser version cannot load the plugin):
1. Right-click the Fuse icon by the clock and choose **Connect Figma**. Fuse writes the plugin files and opens their folder.
2. In Figma (desktop), open the design file. Right-click the canvas, choose Plugins > Development > Import plugin from manifest, and paste the path Fuse shows.
3. Right-click again and run **Fuse Bridge**. Enter the Figma code from the Fuse icon (right-click > Copy the Figma code). You only do this once.
4. Keep the Fuse Bridge window open while Fuse edits. Fuse refuses locked layers, layers on another page, missing fonts, and positioning inside auto layout.

### Blender add-on
Right-click the Fuse icon and choose **Connect Blender**. Fuse installs the add-on into the newest Blender 5.0 or newer on this PC and turns it on. Blender must be closed for this step. If it fails, Fuse shows the zip path and the manual steps (Edit > Preferences > Add-ons > Install from Disk).

## Pictures
Pictures are made by the Codex app, signed in with ChatGPT. Each picture takes about 30 to 60 seconds. You can cancel while it works. Fuse shows a picture; you can keep it, try again or discard it. Kept pictures go to the screenshot folder under `Generated`. Pictures you drop in (PNG or JPEG under 50 MB) can be inserted by a plan.

## Pinterest
Fuse opens a Pinterest search page only after you confirm the exact search words it shows. You circle the pins you like; Fuse does not scrape or download Pinterest.

## Voice
Turn voice on in Settings. Fuse then downloads about 890 MB of speech models (Whisper for recognition, Supertonic for speech) and checks their SHA-256. Recognition runs on your PC. Press and hold to interrupt Fuse while it speaks.

## Settings
Language, voice, Menu key, start with Windows, save screenshots (off by default), and the screenshot folder.

## What leaves this PC
- **Claude Code** (your signed-in account) receives what you typed or said, files you dropped in, and a screen image. For a review, Fuse sends only that area. For a question or an edit, it sends **the whole monitor you are pointing at**, with the names of buttons and text in the window. For an edit, it also sends the contents of the open slide, Figma page or Blender scene.
- **Web search** by Claude: Fuse shows the exact query and waits for your approval. You can also allow searches for the rest of the conversation. Once a file you dropped in is part of a conversation, Fuse refuses web search.
- **Codex** (pictures): receives the prompt, pictures you dropped in, and a screen image if you ask for something based on what is showing.
- **Pinterest**: only the search words you approved, when you open the page.
- Voice recognition and speech run on your PC.
- Fuse does not keep screenshots unless you turn on "save screenshots".

## Where files are kept
- Settings: `%APPDATA%\Fuse\settings.json`
- Log: `%LOCALAPPDATA%\Fuse\log.txt`
- Figma plugin files: `%LOCALAPPDATA%\Fuse\plugins\figma`. Figma code: `%LOCALAPPDATA%\Fuse\figma-code.txt`
- Blender add-on zip: `%LOCALAPPDATA%\Fuse\plugins\fuse_bridge.zip`
- Voice models: the `models` folder next to Fuse.exe (or `FUSE_VOICE_MODELS`)
- Kept screenshots and pictures: your Pictures folder, `Fuse` (or the folder set in Settings)

## Common problems
- **"Claude Code not found" or sign-in message:** install Claude Code and sign in, then try again. A copy installed with npm (`claude.cmd`) is not found.
- **"Codex not found":** install the Codex app and sign in with ChatGPT.
- **Figma plugin will not connect:** check the Fuse Bridge window is open, the code is right, and the file is open in the desktop app. If port 47811 is taken, Fuse says so.
- **Blender add-on will not install:** close Blender, then Connect Blender again, or install the zip by hand.
- **Undo refused:** you changed the file after Fuse. Undo by hand.
- **Nothing happens on hold:** check the keys in the right order, or turn on the Menu key option.
- **Pictures take long:** that is normal; cancel with Esc.

## Not tried yet
- Microphone and speakers: recognition of "Hey Fuse" and interruption were tested only with synthetic voices.
- Figma: the plugin was tested only with a local stand-in, not in real Figma. The browser version is not expected to work.
- PowerPoint: files on OneDrive with AutoSave, Protected View, and several open presentations are untested.
- Blender versions below 5.2, Steam or Store copies, and large scenes are untested.
- Pictures through Codex: only one or two references were tried.
- Canva: not supported.
