# G0.6 — TypeScript checking without Node

Measured 2026-12-10 with the native TypeScript 7 checker (`@typescript/typescript-win32-x64` 7.0.2, `lib/tsc.exe`, 23.4 MB, Apache-2.0) on 50 generated gameplay scripts (~25 lines each) against a small `engine.d.ts`, `strict`, `lib: es2022`, `noEmit`:

| Run | Time |
|---|---|
| First run | 138 ms |
| Second run | 59 ms |
| With one typo | 67 ms, exit 1, `error TS2551: Property 'velocty' does not exist on type 'Entity'. Did you mean 'velocity'?` |

How to repeat: `npm pack @typescript/typescript-win32-x64@7.0.2`, unpack, generate the project as described above and run `tsc.exe -p <dir> --pretty false`.

Decision: bundle `tsc.exe` with the engine as a helper (no Node needed); later keep it alive in LSP mode for incremental checks. The in-process Rust port (`tsrs`) is re-evaluated when it reaches a stable release.

Not yet done: the provider comparison (the same three gameplay tasks written by three providers in TypeScript and Luau). It needs live agent sessions and runs with GameBench in G2.26.
