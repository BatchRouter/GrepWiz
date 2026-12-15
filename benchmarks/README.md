<p align="center"><img src="../.github/wiz-mark.svg" width="64" height="64" alt="GrepWiz"></p>

# GrepWiz content-search benchmark

The benchmark checks whether plain-text GrepWiz keeps pace with grep and ripgrep on two common uses. The first searches a large sequential log, and the second searches a directory of smaller logs.

## Workload

The script generates 128 MiB of ASCII logs with 1,048,576 lines. Each line is 128 bytes and ends in LF. It writes one copy into a large file and another copy into 256 files in 32 directories. The corpus contains 256 marked lines. Each tool searches the same corpus for a fixed string and for a selective end-anchored regular expression. The script compares complete sorted output, including file names, line numbers and matched text, before timing. Timings are warm-cache wall-clock measurements that include subprocess startup and formatting, with output sent to the null device. The script rotates the order of the tools and records individual samples in milliseconds.

```sh
cargo build --release --locked
python benchmarks/compare.py --grepwiz target/release/grepwiz --rg rg --grep grep
```

Windows uses `target/release/grepwiz.exe`. You can supply an absolute path for system or Git for Windows installations of `rg` and GNU `grep`.

## Results

GrepWiz 0.1.0, ripgrep 15.2.0, and GNU grep 3.0 produced the same 256 matching lines in every case. The table shows median milliseconds across nine runs per tool per workload on Windows 11 Pro build 26200. The host had a Ryzen 5 3600 with 6 cores and 12 threads, 32 GiB of RAM, and an NVMe SSD. GrepWiz used `cargo build --release --locked -j 3` with Rust 1.100.1 targeting `x86_64-pc-windows-gnu`.

| Workload | GrepWiz | ripgrep | GNU grep |
| --- | ---: | ---: | ---: |
| Single file, literal | 119.66 | 176.67 | 62.33 |
| Single file, regex | 116.92 | 177.76 | 68.53 |
| Directory, literal | 54.36 | 63.56 | 202.24 |
| Directory, regex | 77.95 | 85.06 | 195.55 |

GNU grep was fastest on the large single file and GrepWiz had the lowest median on the directory. These results cover sparse matches with buffered plain-text output on one Windows host. Search patterns, match density, cache state, file system, CPU, and tool versions can change the relative performance.

The [machine-readable receipt](windows-ryzen-3600.json) records the hardware, tool versions, command arguments, matching-line validation and sample times for each tool.
