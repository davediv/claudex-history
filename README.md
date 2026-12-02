# Claudex History

A macOS app that keeps, searches and resumes your Claude Code and Codex sessions, on your Mac only.

## Platforms

The app is built as one universal bundle, for Apple Silicon and Intel, and runs on macOS 13 (Ventura) or later (NFR-14). The release gate (`bun run gate`, see `scripts/release-gate.ts`) checks the built app on whichever Mac it runs on. Until a Mac of each kind has run it, this is what has been tested:

| Platform                | Tested | How                                                                                                 |
| ----------------------- | ------ | --------------------------------------------------------------------------------------------------- |
| Apple Silicon, macOS 14 | Yes    | The release build, natively, on an M1 Mac with macOS 14.8                                           |
| Intel                   | Partly | The release build's Intel slice under Rosetta 2 on the same Mac, not on an Intel Mac                |
| macOS 13                | No     | The bundle and both slices declare macOS 13.0 as their minimum, but no Mac with macOS 13 has run it |

## Recommended IDE Setup

- [VS Code](https://code.visualstudio.com/) + [Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode) + [rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)
