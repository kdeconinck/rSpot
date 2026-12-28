# Performance Benchmark Baseline

Baseline measurements for `rspot analyze` recorded in Phase 56 to track future optimization work (Phase 57 parallel
analysis, Phase 58 content-hash caching, and lexer/parser/join improvements).

## Environment

- **Date:** 2026-12-28
- **OS:** Linux 6.18.33.2-microsoft-standard-WSL2 x86_64
- **CPU:** AMD Ryzen 7 7700X 8-Core Processor (16 threads)
- **Toolchain:** `rustc 1.101.0 (4fe83d837 2026-12-22)` / `cargo 1.101.0 (6b5fa4792 2026-12-16)`
- **Profile:** `--release`
- **Methodology:** 1 warmup run + 7 measured runs per suite using generated repositories in a temp directory via
  [bench_analyze.rs](../app/crates/rspot-cli/examples/bench_analyze.rs). Both end-to-end CLI wall time
  (`rspot analyze --no-color`) and an in-process stage breakdown (`rspot-core` directly) are reported.

## How to Reproduce

Run from the `app/` directory:

```sh
cargo build --release --bin rspot
cargo run --release --example bench_analyze -- --files 300
cargo run --release --example bench_analyze -- --files 1000
```

> **Note:** After Phase 58 (default content-hash caching), `bench_analyze.rs` runs `rspot analyze --no-color`
> without `--no-cache` across 1 warmup + 7 measured runs against the same temp directory, so measured runs now
> include warm `.spot-cache/` hits rather than cold pre-cache analysis.

## Baseline Results — 300 Files per Suite

End-to-end CLI (`rspot analyze --no-color`):

| Suite | Files | Excl | KiB | Findings | Min ms | Med ms | Max ms | Files/s | MiB/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 300 | 0 | 153.8 | 27 | 7.42 | 7.67 | 7.97 | 39,104 | 19.6 |
| `policy-suite` | 300 | 0 | 178.7 | 14 | 13.02 | 13.43 | 14.00 | 22,336 | 13.0 |
| `app-code-suite` | 300 | 15 | 278.4 | 35 | 36.16 | 37.17 | 39.27 | 8,070 | 7.3 |

In-process pipeline breakdown (median ms):

| Suite | Def | IO | Eval | Cross | Total | Eval % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 0.04 | 2.28 | 4.33 | 0.03 | 6.68 | 64.8% |
| `policy-suite` | 0.08 | 1.95 | 7.28 | 0.57 | 9.88 | 73.6% |
| `app-code-suite` | 0.09 | 2.05 | 31.67 | 0.32 | 34.43 | 92.0% |

## Baseline Results — 1,000 Files per Suite

End-to-end CLI (`rspot analyze --no-color`):

| Suite | Files | Excl | KiB | Findings | Min ms | Med ms | Max ms | Files/s | MiB/s |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 1,000 | 0 | 512.7 | 90 | 23.05 | 23.84 | 24.07 | 41,939 | 21.0 |
| `policy-suite` | 1,000 | 0 | 595.8 | 43 | 42.61 | 43.50 | 45.36 | 22,986 | 13.4 |
| `app-code-suite` | 1,000 | 50 | 927.9 | 111 | 120.06 | 121.66 | 126.65 | 8,219 | 7.4 |

In-process pipeline breakdown (median ms):

| Suite | Def | IO | Eval | Cross | Total | Eval % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 0.07 | 7.41 | 14.22 | 0.11 | 21.89 | 65.0% |
| `policy-suite` | 0.12 | 5.90 | 24.86 | 3.25 | 34.07 | 73.0% |
| `app-code-suite` | 0.12 | 6.41 | 104.93 | 1.47 | 113.93 | 92.1% |

## Key Observations

- **Per-file evaluation dominates runtime:** `Eval` accounts for **64.8%–92.1%** of in-process time across all three
  suites, peaking at **92.1%** on `app-code-suite` (balanced delimiters, `where` expressions, string helpers,
  `contains`, and `fact` extraction). This makes **Phase 57 (parallel per-file analysis)** and **Phase 58
  (content-hash cache)** high-leverage optimizations.
- **Definition compilation is negligible:** parsing and lowering `.rspot` files takes `0.04–0.12 ms`.
- **Linear throughput scaling:** file/s throughput stays nearly flat from 300 to 1,000 files
  (`json-config-suite`: 39.1k → 41.9k, `policy-suite`: 22.3k → 23.0k, `app-code-suite`: 8.1k → 8.2k).
- **Cross-file join cost warrants watching:** on `policy-suite`, `Cross` grows from `0.57 ms` at 300 files to
  `3.25 ms` at 1,000 files (~5.7× for 3.3× files). Future work can index join keys if large repos become
  cross-file-bound.

## Phase 57 — Parallel Per-File Analysis (`std::thread::scope`)

End-to-end CLI (`rspot analyze --no-color`, `--release`, same environment and methodology as above):

### 300 Files per Suite

| Suite | Files | Excl | KiB | Findings | Min ms | Med ms | Max ms | Files/s | MiB/s | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 300 | 0 | 153.8 | 27 | 5.25 | 5.58 | 6.03 | 53,775 | 26.9 | 1.37× |
| `policy-suite` | 300 | 0 | 178.7 | 14 | 7.73 | 8.07 | 8.54 | 37,160 | 21.6 | 1.66× |
| `app-code-suite` | 300 | 15 | 278.4 | 35 | 8.40 | 8.54 | 9.09 | 35,120 | 31.8 | 4.35× |

### 1,000 Files per Suite

| Suite | Files | Excl | KiB | Findings | Min ms | Med ms | Max ms | Files/s | MiB/s | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `json-config-suite` | 1,000 | 0 | 512.7 | 90 | 12.48 | 13.22 | 17.15 | 75,645 | 37.9 | 1.80× |
| `policy-suite` | 1,000 | 0 | 595.8 | 43 | 21.47 | 24.41 | 27.53 | 40,972 | 23.8 | 1.78× |
| `app-code-suite` | 1,000 | 50 | 927.9 | 111 | 23.87 | 24.16 | 24.88 | 41,392 | 37.5 | 5.04× |

- **Eval-heavy suites see the largest gains:** `app-code-suite` drops from `37.17 ms` to `8.54 ms` (4.35×) at 300
  files and from `121.66 ms` to `24.16 ms` (5.04×) at 1,000 files.
- **IO/startup-bound suites still improve significantly:** `json-config-suite` reaches 75.6k files/s (1.80×) and
  `policy-suite` reaches 41.0k files/s (1.78×) at 1,000 files.
- **In-process stage breakdown is unchanged:** `bench_analyze.rs` runs `rspot-core` sequentially to keep the
  single-threaded pipeline baseline comparable across optimization phases.
