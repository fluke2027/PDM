# PDM

Fast downloads, videos and torrents for Windows, in one small program with a classic or a modern look and a choice of themes.

**[Download PDM-Setup.exe](../../releases/latest)** (Windows 10 or 11, 64-bit, about 4 MB, no administrator rights needed)

![The modern look](docs/modern.png)

![The classic look](docs/main-dark.png)

## Features

**Downloading**
- Up to 32 connections per file. Idle connections take over work from slow ones.
- HTTP, HTTPS and FTP, with pause and resume, even after a restart, crash or lost connection.
- Streaming video (HLS and DASH) with a choice of quality. Sound and picture are joined by [FFmpeg](https://ffmpeg.org), which comes with PDM.
- YouTube videos, with a choice of quality or only the sound. Paste the address or use the button on the video. PDM asks [yt-dlp](https://github.com/yt-dlp/yt-dlp) where the video is and downloads it with its own connections, limits and pausing.
- Batch downloads (`episode*.mkv`), a site grabber, and import and export of lists, including `.ef2` files.

**Torrents**
- `.torrent` files and magnet links: add them from the menu, by dragging, from the clipboard or from the browser. Choose which files or whole folders you want, also after the download has started.
- Select a torrent in the list and its files open below it, with how far each one is. Tick a file or a folder there and PDM follows at once.
- Download in sequential order, or get the first and last pieces first, to watch a video while it is still coming in.
- Finds people through trackers, DHT and each other. Every piece is checked, and people who send bad data are dropped.
- Shares finished torrents until a ratio you choose, with an upload limit. Sharing can be turned off.
- Sorted into groups in the sidebar: downloading, seeding, paused, active, inactive, completed and failed.

![A torrent downloading](docs/torrent-progress.png)

![Four of the themes](docs/themes.png)

**Organising**
- Your own categories, each with its file types and folder. Torrents have one of their own. Search with Ctrl+F.
- Several queues, each with an order, a schedule (weekdays or a single date) and something to do afterwards: exit, sleep or shut down, with 60 seconds to cancel.
- Speed limits for everything or one download, and a data limit such as 5 GB every 4 hours.

**Browser** (Chrome, Edge, Brave and other Chromium browsers, and Firefox 142 or later)
- Takes over downloads, including ones that need a login. Hold Alt while clicking to leave one to the browser.
- A download button on videos, YouTube included, and "Download all links" in the right-click menu.
- Choose in Options which file types, sizes and sites it applies to.

**Also**
- Two looks: classic, with a toolbar and a table, or modern, with a sidebar, cards that fill up as they download, and a live speed graph. Switch at any time in View, Interface.
- Themes for both: Light, Dark, AMOLED (pure black), Mocha, Cappuccino, Midnight, Forest, Plum and Rose, or match Windows.
- Starts with Windows if you like: hidden in the tray, minimized on the taskbar, or with its window open.
- Updates itself: PDM looks for a new version once a day and asks before installing it. Downloads pause for a moment and then carry on.
- Drag finished files from the list or from the finished window into a folder or another program, such as a browser or a chat. They are copied; hold Shift to move them, and PDM's list follows.
- Virus scan of finished files with Windows Defender or your own scanner. It can be turned off in Options, More.
- Asks for the name and password when a server wants a login, and can remember them for that site (encrypted for your Windows account).
- Shows how far a download is on the taskbar icon: yellow when paused, red when it failed.
- The arrow in a download window's title bar hides it in the tray while the download goes on. The green arrow icon there brings it back.
- Proxy, sounds, tray icon, and a floating drop target for links.

## Install

Run `PDM-Setup`. It installs for your account only, adds shortcuts, and connects PDM to your browsers. PDM tells you when there is a new version, or use Help, Check for updates; your settings and downloads stay. To remove PDM, use Windows Settings, Apps.

The setup isn't signed with a paid certificate, so Windows may say it doesn't know the publisher. Choose More info, then Run anyway. You can compare the file with `SHA256SUMS.txt` on the release page first.

**Adding the browser extension.** Browsers let only you add an extension that isn't from their store. At the end, setup shows your browsers with a button each, which opens a short guide in that browser. Firefox needs no guide: it asks whether to add PDM. You can come back to it in Options, Browser, Add to a browser.

**Portable:** `PDM-Portable` on the release page runs without installing, from any folder or USB stick. It keeps its settings, list and torrents beside itself in `PDM-Data`, so move the two together. To update it, save the new version in the same folder. Saved passwords and logins only work on the Windows account that saved them; they stay stored while you use PDM elsewhere. Connecting a browser, starting with Windows and opening torrents by default are settings of the PC, so choose them again on each one.

For unattended installs: `PDM-Setup.exe /S [/D=folder] [/STARTUP=tray|taskbar|window] [/YOUTUBE]`. The last one gets yt-dlp and Deno too.

**For YouTube:** PDM needs yt-dlp, and Deno or Node.js for yt-dlp to work with. Setup gets what is missing from GitHub (about 70 MB) unless you untick that. The portable version, and PDM without it, offer it with your first YouTube video. PDM checks each file against the SHA-256 GitHub lists for it, and keeps its copy of yt-dlp up to date. If you already have yt-dlp, PDM uses yours; its location can be set in Options, More. When YouTube changes something, downloads can fail until yt-dlp catches up, usually within days. Only download what you have permission for: YouTube's terms don't allow it otherwise.

## Privacy and security

PDM has no accounts, ads or tracking. It contacts the servers your downloads come from, and once a day GitHub, to look for a new version. You can turn that off in Options, More. If PDM got yt-dlp for you, it also looks there for a newer one when you download from YouTube: every three days, or when a video can't be read.

- Updates are signed with a key that is kept offline. PDM refuses anything that isn't signed with it, doesn't match, or is older than what you have.
- The browser starts `PDM.exe` as a native messaging host, which passes downloads to the running program over a pipe that only your Windows account can open. No network port is used. The site's cookies come along; they are encrypted on disk and deleted when the download completes.
- With torrents you connect directly to other people. They can see your internet address and what you are downloading, as with any torrent program. A proxy set in PDM is used for trackers only.
- Names can't leave the download folder. Files that Windows acts on by itself (`desktop.ini`, `.lnk`, `.url`, `.library-ms` and similar) are saved with `.download` added. Rename them if you do want them.
- Every downloaded file is marked as coming from the internet, so SmartScreen and Office stay careful with it.
- Logins only go to the exact server they were given for, or its https version. Cookies go to their own site, and other sites don't see the address of the page you came from.
- Certificates are always checked, and TLS 1.2 is the oldest version accepted.
- Torrent trackers and video playlists from the internet can't send PDM to your PC or local network.
- yt-dlp only gets the address of a YouTube video, never your cookies or sign-in, and its own settings files are ignored. It ends together with the task it was started for.
- FFmpeg may only read the pieces PDM gives it, as sound or picture. PDM's own FFmpeg can only do that one job: it can't reach the network, and PDM checks that it is unchanged each time before using it.
- Windows' own files are only loaded from the Windows folder, never from the folder PDM or a download is in.

Found a security problem? Please report it privately through the repository's Security tab.

## What it doesn't do

- Copy-protected video (Netflix and similar) and live streams.
- YouTube playlists, and videos that need a sign-in: private, for members or age-restricted.
- FTP over TLS, and SOCKS proxies.
- Torrents that exist only in the newer v2 format, encrypted torrent connections, µTP, and opening a port on your router. Sharing works best if you allow incoming connections in Options, Torrents.

## Command line

`PDM.exe [--tray | --min] [--home folder] [link, magnet link or .torrent file]`. Options after a link are ignored. Settings and the list are kept in `%APPDATA%\PDM`, in `PDM-Data` for the portable version, or in the `--home` folder.

## Build and test

- `ffmpeg/build.sh` and then `ffmpeg/pack.ps1` make the small FFmpeg inside PDM (`assets/ffmpeg.lzms`) from FFmpeg's own source. This is only needed for a new FFmpeg version, and takes GCC (MinGW-w64) and make.
- `build.cmd` makes everything a release needs in `dist`. It needs Rust 1.82 or later with the `x86_64-pc-windows-gnu` target. The only library used is `windows-sys`, Microsoft's bindings to Windows itself.
- `run-tests.sh` (Git Bash) runs the engine against local servers that misbehave on purpose, and drives the real windows off-screen, saving screenshots to `target\shots`. Add `release` to test the optimised build.
- `tests\setup-test.ps1` installs, updates and removes PDM in a temporary folder. `tests\update-test.ps1` lets it update itself from a local server. `tests\portable-test.ps1` runs the portable version from a drive whose letter changes.
- To publish your own builds with updates, run `release-key.ps1` once, and change the address in `src/update.rs`. `build.cmd` then makes a signed `update.txt` to attach to each release.
- `node tests/extension-test.mjs` checks the extension in simulation, and `tests\browser-test.ps1 -Browser <path>` runs it in a throwaway profile of a real browser. `tests\firefox-test.ps1 -Browser <path to firefox.exe>` does the same in Firefox, without showing its window.

| File | What it does |
|---|---|
| `src/engine.rs` | Downloads, queues, schedules, limits, saving |
| `src/http.rs`, `src/ftp.rs`, `src/net.rs` | Connections |
| `src/media.rs`, `src/stream.rs` | Streaming video |
| `src/tube.rs` | YouTube, through yt-dlp |
| `src/bt.rs`, `src/swarm.rs`, `src/torrent.rs` | Torrents: files and links, the protocol, and running them as downloads. Written from the public BitTorrent specifications. |
| `src/grab.rs` | Link lists, site grabber, batches, import and export |
| `src/browser.rs`, `extension/`, `firefox/` | The link to browsers, and what is different for Firefox |
| `src/install.rs`, `src/update.rs` | Setup, removal and signed updates |
| `src/app.rs`, `src/dialogs.rs`, `src/tools.rs`, `src/ui.rs` | Windows |

## Licence

MIT for PDM itself. It includes a build of [FFmpeg](https://ffmpeg.org) 9.1, a separate program under the [LGPL 2.1 or later](ffmpeg/LICENCE.txt). Its unchanged source code is in the branch [`ffmpeg-source`](../../tree/ffmpeg-source) and on ffmpeg.org.
