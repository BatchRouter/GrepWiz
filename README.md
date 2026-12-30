<p align="center"><img src=".github/wiz-mark.svg" width="96" height="96" alt=""></p>
<h1 align="center">GrepWiz</h1>
<p align="center">Search file contents from your desktop or terminal and preview replacements before editing.</p>

## Install

**[Download the universal installer for GrepWiz (.ewz)](https://github.com/BatchRouter/GrepWiz/releases/latest/download/GrepWiz-Setup.ewz)**

Windows, macOS and Linux, on x64 and ARM64.

Open the file with [ExeWiz](https://batchrouter.github.io/ExeWiz/). To install several apps at once, use [StoreWiz](https://batchrouter.github.io/StoreWiz/). Native downloads are also available below. [Installer SHA-256 checksums](https://github.com/BatchRouter/GrepWiz/releases/latest/download/SHA256SUMS)


---

**Windows x64 · PowerShell with [Scoop](https://scoop.sh/)**

```powershell
scoop install https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/grepwiz.json
```

**macOS and Linux · Terminal**

```sh
installer=$(curl -q -fsSL --proto '=https' --proto-redir '=https' https://batchrouter.github.io/GrepWiz/install.sh) && [ -n "$installer" ] && sh -c "$installer" sh v0.3.4
```

<details>
<summary>Portable archives, standalone Windows installer, and PATH</summary>

Download and run the standalone Windows installer from a folder where you can save the script. [Read the installer](https://batchrouter.github.io/GrepWiz/install.ps1).

```powershell
Invoke-WebRequest 'https://batchrouter.github.io/GrepWiz/install.ps1' -UseBasicParsing -OutFile install.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 v0.3.4
```

Add `%LOCALAPPDATA%\GrepWiz` to PATH after using the standalone Windows installer. Windows also has a GrepWiz shortcut in Start. Add `${XDG_BIN_HOME:-$HOME/.local/bin}` to `PATH` on macOS and Linux to run `gwz` by name. With Rust installed, run `cargo install --locked --path .` from a checkout to install into Cargo's binary directory.

The scripts are also in each release: [install.sh](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/install.sh) and [install.ps1](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/install.ps1).

</details>

### Downloads

| System | Installer | Without installing |
| --- | --- | --- |
| Every system, with [ExeWiz](https://github.com/BatchRouter/ExeWiz) | [GrepWiz-Setup.ewz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/GrepWiz-Setup.ewz) |  |
| Windows x64 | [Setup](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-windows-x64-setup.exe) | [ZIP](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-x86_64-pc-windows-msvc.zip) |
| Windows ARM64 | [Setup](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-windows-arm64-setup.exe) | [ZIP](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-aarch64-pc-windows-msvc.zip) |
| macOS 11 or later | [Disk image](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-macos-universal.dmg), [Package](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-macos-universal.pkg) | [Apple silicon](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-aarch64-apple-darwin.tar.gz), [Intel](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-x86_64-apple-darwin.tar.gz) |
| Linux x64 | [DEB](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-x64.deb), [RPM](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-x64.rpm) | [AppImage](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-x64.AppImage), [tar.gz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-x86_64-unknown-linux-gnu.tar.gz) |
| Linux ARM64 | [DEB](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-arm64.deb), [RPM](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-arm64.rpm) | [AppImage](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-linux-arm64.AppImage), [tar.gz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/grepwiz-0.3.4-aarch64-unknown-linux-gnu.tar.gz) |

The Windows setup, DEB and RPM put GrepWiz in the app menu and `gwz` on your `PATH`. On macOS the disk image and the package have the app. The package also puts the commands on your `PATH`, and the archives have the commands only. [SHA256SUMS](https://github.com/BatchRouter/GrepWiz/releases/download/v0.3.4/SHA256SUMS) lists the checksum of every file. The programs are not signed by Microsoft or Apple, so your system can warn when you open one. On Linux you need glibc 2.35 or later and OpenGL.

[Website](https://batchrouter.github.io/GrepWiz/) · [Downloads](https://github.com/BatchRouter/GrepWiz/releases) · [Docs](https://batchrouter.github.io/DocWiz/grepwiz/) · [Contribute](CONTRIBUTING.md)

![GrepWiz terminal transcript showing context and a replacement preview](assets/grepwiz-terminal.png)

## Quick start

Launch the desktop from your current folder.

```sh
gwz desktop .
```

Choose **Locations** to add files or folders. Enter a regex or select **Literal** for text matching, then press Enter in the search field. **Filters** includes file globs, hidden files, ignore rules and nearby context lines. Select a result to inspect its location and highlighted matches. **Preview replacement** shows how each matching line would change, including regex capture substitutions. Use **Copy location** to copy a path, line number and character column for your editor. **Export JSONL** writes the displayed results to a new file.

Press Ctrl+F (Command+F on macOS) to focus search, Alt+Up or Alt+Down to move between matches, and Esc to cancel a running search. The desktop retains up to 8,000 lines or 16 MiB of result data, including context. Narrow the search when the limit is reached. The desktop reports lines and previews larger than 64 KiB in its error list.

**Terminal**

Use `gwz` in the terminal. `grepwiz` remains installed for existing commands and scripts. Run `gwz -- desktop` to search for the pattern `desktop`.

From the GrepWiz source directory, find uses of `Searcher` in its Rust code and show the surrounding lines.

```sh
gwz -F -C 1 'Searcher' src
```

Search Rust files for function declarations and emit a JSON object for each matching line.

```sh
gwz --json -g '*.rs' 'fn\s+\w+' src
```

Pipe lines into the tool or pass `-` to use standard input explicitly. Keep the output file separate from the input. If GrepWiz detects that they are the same file, it reports the conflict on standard error even with `--json`. A shell can truncate a file before GrepWiz starts when you use `>`.

```sh
printf 'status: ready\nstatus: error\n' | gwz -F 'error' -
```

```powershell
'status: ready', 'status: error' | gwz -F 'error' -
```

A replacement preview prints the original matching line and its rewritten text. Files are read-only.

```sh
gwz -F --replace 'Scanner' 'Searcher' src
```

## Features

In builds with DesignWiz 0.9 or later, settings groups have borders by default. To hide them in GrepWiz and other compatible Wiz apps, turn off **Show settings borders** in [ShellWiz](https://batchrouter.github.io/ShellWiz/) under **Themes**.

- **Line search.** The default pattern syntax supports Unicode, character classes, anchors, alternatives and captures. Use `-F` for literal text and `-i` for case-insensitive search. The Rust regex engine supports single-line matches and excludes lookaround and pattern backreferences. Use `--` before a pattern that starts with `-`.
- **Directory search.** Walks run on up to eight workers by default. `--threads N` adjusts the worker count. Directory search honors `.ignore` and Git ignore rules and skips hidden entries and symlinks by default. `--hidden` and `--no-ignore` change the first two filters. A repeatable `-g` accepts inclusion globs and `!` exclusion globs. Matching inclusion globs can select hidden or ignored paths. Explicit files bypass traversal filters. A link or pipe that you name is followed. Omit paths to search piped standard input or the current directory.
- **Context and limits.** `-C N`, `-B N`, and `-A N` show nearby lines once. `--max-matches N` scans sequentially and stops at the Nth matching line, across all inputs. It omits trailing context after that line. Parallel directory results can arrive in different file orders.
- **Replacement preview.** `--replace TEMPLATE` previews all matches on each line. Regex templates support `$1`, `${name}` and `$$` for a literal dollar sign. Literal search uses the supplied replacement text verbatim.
- **Text formats.** GrepWiz handles LF, CRLF, and final lines without a terminator. It detects UTF-8 and UTF-16 byte-order marks, then searches decoded text. It stops searching an input at its first NUL byte after decoding. The per-worker search buffer is capped at 64 MiB. A line or context window that requires a larger search buffer produces an error. When output goes to a terminal, control characters in paths and lines are shown as escapes such as `\u{1b}`. Redirected output keeps them, and gets the bytes of lines and paths as they are in the file and on disk, UTF-8 or not. On Windows, a path that is not valid Unicode is shown with U+FFFD.
- **Exit codes.** `0` means at least one match, `1` means no match, and `2` means an error occurred. Input errors can coexist with matches from other inputs. A rule in an ignore file that cannot be used is reported without changing the exit code.

### JSON Lines

Use `--json` for one complete JSON object per line. The following example illustrates a `match` record.

```json
{"type":"match","path":"src/main.rs","line_number":17,"text":"use grep_searcher::Searcher;","submatches":[{"start":19,"end":27}]}
```

`path` is `-` for stdin. `line_number` is one-based. The half-open `submatches` ranges use zero-based UTF-8 byte offsets within `text`, with any line ending removed. If a line contains invalid UTF-8, decode `bytes_base64` to recover the bytes addressed by the ranges. `path_bytes_base64` and `path_encoding` (`unix-bytes` or `utf-16le`) are present for paths that cannot be represented losslessly in UTF-8. Match records include `replacement` for previews and `replacement_bytes_base64` if the preview contains invalid UTF-8. `context` records have `path`, `line_number`, and `text`, with `bytes_base64` when needed. `error` records contain `path` and `message`. The path is `null` for pathless failures such as an invalid regex. Command-line syntax errors use standard error.

## Research and benchmarks

GrepWiz uses the same Rust search components as ripgrep for regex matching, buffered line search, and parallel traversal. It computes JSON ranges and replacement captures when requested. GrepWiz 0.1.0 took 54–78 ms on the directory workload and 117–120 ms on the single file. See the [benchmark method and results](benchmarks/README.md) for verified GNU grep and ripgrep comparisons on synthetic inputs.

![Median elapsed times for literal and regex searches across three tools](docs/assets/search-timings.png)

## Build from source

Use Rust 1.92 or newer with your platform's Rust linker. Linux desktop builds need the Wayland, X11, xkbcommon and OpenGL development libraries that [BuildWiz](https://github.com/BatchRouter/BuildWiz/blob/main/scripts/app.py) lists as `LINUX_BUILD`. Run these commands from a checkout.

```sh
cargo build --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The release directory contains `gwz` and `grepwiz` (`.exe` on Windows). Use `cargo install --locked --path .` to install both into Cargo's binary directory or add `--no-default-features` for a terminal-only build.

To see changes in the window while you write them, use [live mode](https://github.com/BatchRouter/CoreWiz/blob/dev/AI/instructions/live.md) from CoreWiz.

## The Wiz family

GrepWiz searches file content. [SearchWiz](https://batchrouter.github.io/SearchWiz/) finds files and folders by name, and [McpWiz](https://batchrouter.github.io/McpWiz/) connects Wiz tools to MCP clients. Browse [StartWiz](https://batchrouter.github.io/StartWiz/), read the [suite documentation](https://batchrouter.github.io/DocWiz/), or explore the [CoreWiz developer workspace](https://github.com/BatchRouter/CoreWiz). The Wiz family is published by [BatchRouter](https://batchrouter.com).

## License

GrepWiz is available under the [Apache License 2.0](LICENSE).
