<h1 align="center"><img src="docs/assets/grepwiz.svg" width="48" height="48" alt=""><br>GrepWiz</h1>
<p align="center">Search inside files and streams. Preview text replacements and send structured matches to scripts and agents.</p>
<p align="center">
  <a href="https://batchrouter.github.io/GrepWiz/">Product site</a>
  · <a href="https://batchrouter.github.io/DocWiz/grepwiz/">GrepWiz documentation</a>
  · <a href="https://github.com/BatchRouter/GrepWiz/releases">Downloads</a>
  · <a href="https://batchrouter.com">BatchRouter</a>
</p>

![GrepWiz terminal transcript showing context and a replacement preview](assets/grepwiz-terminal.png)

## Install

The installers download the v0.1.0 portable package and verify its SHA-256 checksum. Use the [release page](https://github.com/BatchRouter/GrepWiz/releases/tag/v0.1.0) for release notes and packaged assets.

**Windows x64, 64-bit PowerShell**

```powershell
Invoke-WebRequest https://batchrouter.github.io/GrepWiz/install.ps1 -OutFile install.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File .\install.ps1 v0.1.0
& "$env:LOCALAPPDATA\GrepWiz\grepwiz.exe" --version
```

**macOS Intel or Apple Silicon and Linux x64, POSIX shell and curl**

```sh
curl -fsSLo install.sh https://batchrouter.github.io/GrepWiz/install.sh
sh ./install.sh v0.1.0
"${XDG_BIN_HOME:-$HOME/.local/bin}/grepwiz" --version
```

Add `%LOCALAPPDATA%\GrepWiz` on Windows or `${XDG_BIN_HOME:-$HOME/.local/bin}` on macOS and Linux to `PATH` to run `grepwiz` by name. With Rust installed, run `cargo install --locked --path .` from a checkout to install into Cargo's binary directory.

**Portable downloads**

[Windows x64 ZIP](https://github.com/BatchRouter/GrepWiz/releases/download/v0.1.0/grepwiz-0.1.0-x86_64-pc-windows-msvc.zip) · [macOS Intel tar.gz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.1.0/grepwiz-0.1.0-x86_64-apple-darwin.tar.gz) · [macOS Apple Silicon tar.gz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.1.0/grepwiz-0.1.0-aarch64-apple-darwin.tar.gz) · [Linux x64 tar.gz](https://github.com/BatchRouter/GrepWiz/releases/download/v0.1.0/grepwiz-0.1.0-x86_64-unknown-linux-gnu.tar.gz) · [SHA256SUMS](https://github.com/BatchRouter/GrepWiz/releases/download/v0.1.0/SHA256SUMS)

## Quick start

From the GrepWiz source directory, find uses of `Searcher` in its Rust code and show the surrounding lines.

```sh
grepwiz -F -C 1 'Searcher' src
```

Search Rust files for function declarations and emit a JSON object for each matching line.

```sh
grepwiz --json -g '*.rs' 'fn\s+\w+' src
```

Pipe lines into the tool or pass `-` to use standard input explicitly.

```sh
printf 'status: ready\nstatus: error\n' | grepwiz -F 'error' -
```

```powershell
'status: ready', 'status: error' | grepwiz -F 'error' -
```

A replacement preview prints the original matching line and its rewritten text. Files are read-only.

```sh
grepwiz -F --replace 'Scanner' 'Searcher' src
```

## Features

- **Line search.** The default pattern syntax supports Unicode, character classes, anchors, alternatives and captures. Use `-F` for literal text and `-i` for case-insensitive search. The Rust regex engine supports single-line matches and excludes lookaround and pattern backreferences. Use `--` before a pattern that starts with `-`.
- **Directory search.** Walks run on up to eight workers by default. `--threads N` adjusts the worker count. Directory search honors `.ignore` and Git ignore rules and skips hidden entries and symlinks by default. `--hidden` and `--no-ignore` change the first two filters. A repeatable `-g` accepts inclusion globs and `!` exclusion globs. Matching inclusion globs can select hidden or ignored paths. Explicit regular files bypass traversal filters. Omit paths to search piped standard input or the current directory.
- **Context and limits.** `-C N`, `-B N`, and `-A N` show nearby lines once. `--max-matches N` scans sequentially and stops at the Nth matching line, across all inputs. It omits trailing context after that line. Parallel directory results can arrive in different file orders.
- **Replacement preview.** `--replace TEMPLATE` previews all matches on each line. Regex templates support `$1`, `${name}` and `$$` for a literal dollar sign. Literal search uses the supplied replacement text verbatim.
- **Text formats.** GrepWiz handles LF, CRLF, and final lines without a terminator. It detects UTF-8 and UTF-16 byte-order marks, then searches decoded text. It stops searching an input at its first NUL byte after decoding. The per-worker search buffer is capped at 64 MiB. A line or context window that requires a larger search buffer produces an error.
- **Exit codes.** `0` means at least one match, `1` means no match, and `2` means an error occurred. Input errors can coexist with matches from other inputs.

### JSON Lines

Use `--json` for one complete JSON object per line. The following example illustrates a `match` record.

```json
{"type":"match","path":"src/main.rs","line_number":17,"text":"use grep_searcher::Searcher;","submatches":[{"start":19,"end":27}]}
```

`path` is `-` for stdin. `line_number` is one-based. The half-open `submatches` ranges use zero-based UTF-8 byte offsets within `text`, with any line ending removed. If a line contains invalid UTF-8, decode `bytes_base64` to recover the bytes addressed by the ranges. `path_bytes_base64` and `path_encoding` (`unix-bytes` or `utf-16le`) are present for paths that cannot be represented losslessly in UTF-8. Match records include `replacement` for previews and `replacement_bytes_base64` if the preview contains invalid UTF-8. `context` records have `path`, `line_number`, and `text`, with `bytes_base64` when needed. `error` records contain `path` and `message`. The path is `null` for pathless failures such as an invalid regex. Command-line syntax errors use standard error.

## Research and benchmarks

GrepWiz uses the same Rust search components as ripgrep for regex matching, buffered line search, and parallel traversal. It computes JSON ranges and replacement captures when requested. In the 128 MiB Windows comparison, GrepWiz took 54–78 ms on the directory workload and 117–120 ms on the single file. See the [benchmark method and results](benchmarks/README.md) for verified GNU grep and ripgrep comparisons on synthetic inputs.

![Median elapsed times for literal and regex searches across three tools](docs/assets/search-timings.png)

## Build from source

Use Rust 1.85 or newer with your platform's Rust linker. Run these commands from a checkout.

```sh
cargo build --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo package --locked --allow-dirty
```

The executable is `target/release/grepwiz` (`target\release\grepwiz.exe` on Windows). Run `cargo install --locked --path .` to install it into Cargo's binary directory.

## The Wiz family

GrepWiz searches file content. [SearchWiz](https://batchrouter.github.io/SearchWiz/) finds files and folders by name, and [McpWiz](https://batchrouter.github.io/McpWiz/) connects Wiz tools to MCP clients. Browse [StartWiz](https://batchrouter.github.io/StartWiz/), read the [suite documentation](https://batchrouter.github.io/DocWiz/), or explore the [CoreWiz developer workspace](https://github.com/BatchRouter/CoreWiz). The Wiz family is published by [BatchRouter](https://batchrouter.com).

## License

GrepWiz is available under the [Apache License 2.0](LICENSE).
