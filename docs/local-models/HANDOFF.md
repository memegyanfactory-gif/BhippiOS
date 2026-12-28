# Open models: handoff

For whoever continues this work. Updated after every step. The plan with its checkboxes is
`docs/local-models-plan.md`; the project's rules are in `docs/HANDOFF.md`.

## Where it stands (2026-12-28, 22:55; the owner sleeps and said: continue and complete the task)

- Everything is on `feat/local-models`; `feat/video-section` (b5ac304) is merged into it. Nothing is in `main`, pushed
  or installed. **Pushing, publishing and installing wait for the owner's yes.**
- First full test run: 3,780 passed, 3 failed (token budgets, one text in a new test); changed, being tested again.
- Left, in this order: tests; `cargo clippy --workspace --all-targets -- -D warnings`; the 4K numbers
  (`D:/BhippiBuild/film/heavy/measure.sh` and `measure_export.sh`, results in its `out/`, into `docs/video-plan.md` §20 and
  VE10); all talks with `talks.sh qwen4 …` and `talks.sh mistral5nano …`; a model that is in no list, downloaded with Get
  models; a small game each; screenshots of the changed screens; `docs/HANDOFF.md` checks, codemap; `main` forward.
- Another chat (Manga VOX) uses this PC too and cannot be messaged: run `quiet.sh` before anything heavy.

## Start here (stopped 2026-12-28 in the evening, the owner is changing accounts)

Nothing of ours runs any more. Everything is committed on `feat/local-models`. State of the last commit:

- `cargo check -p bhippi` passed with the placement steps for Mistral (`Step`, `HELD`, `spare_with`,
  `guesser_helps`). **Edited after that and not compiled or tested yet:**
  - `crates/bhippi-mcp/src/chats.rs`: `more_tools` with `arguments: {}` shows the tool's parameters when some
    are required; other wrong arguments get the parameters with the error.
  - `crates/bhippi-game/src/agent.rs`, `inside`: a full path inside the project is accepted. Add a test.
  - `app/src/smoke_models.rs`: `BHIPPI_SMOKE_SAY_LIMIT` (seconds for one message).
  - `app/src/local_models/hub.rs`: ignored test `live_the_newest_engine_is_fetched_and_runs`.
  - `docs/local-models/live.py`: `LIVE_DIR` (work in that folder), `LIVE_LIMIT` (seconds for the whole run).
- The build with these edits was stopped half way on the owner's word, so `bhippi.exe` in the build folder is
  older than the code. Mistral's first real chat had not begun.
- Last full test run, before these edits: app 380, mcp 104 and ui 354 passed.

Next, in this order:

1. Build, then `cargo test -p bhippi -p bhippi-game -p bhippi-mcp`.
2. `cargo test -p bhippi live_the_newest_engine -- --ignored --nocapture`: the app fetches the newest engine
   itself. Mistral does not run in the app without it (the live run is offline).
3. `BHIPPI_SMOKE_MODEL=mistral5nano python live.py talks/plan.json`, then `picture`, `browser-subchat`,
   `phone-film`. Mistral has not answered in the app yet, only in `bench.py`. Look at the pictures.
4. Read every failed or wasted tool call of both models and fix the causes (owner: before the big test).
5. A small game by each model, only as a test that both can (owner, 2026-12-28: "don't make a big game, make a
   smaller game"). The real comparison (step 6 of the list below) waits until everything is fixed, committed, pushed
   and installed here **and the owner says to run it**: it is for a YouTube video, so it must be fair (same prompt,
   same follow-ups, same settings, quiet PC, each model in a folder of its own) and the screen is recorded
   (`scripts/record-window.ps1` records a window), without sound playing.
6. The rest of the list below.

The owner paused the video chat so that this work has the PC to itself: tell them when the heavy testing is
over. Also tell them about the 42 GB of kept folders on drive C (end of this file) and ask before installing,
publishing or merging. Asked by the owner and built: Get models offers the best model for this PC.

## Where it is

- Worktree `.claude/worktrees/local-models`, branch `feat/local-models`. Nothing merged or installed: the
  owner is asked first. Another chat works in the main folder on the video section: never touch it.
- Builds go to `D:/BhippiBuild/local-models` (`CARGO_TARGET_DIR`), `CARGO_BUILD_JOBS` at most 5.
- Harness: OpenCode over ACP (owner agreed). Engine: llama.cpp's Vulkan build, started by Bhippi.

## Done (built)

- Loading and ready states in the chat, eject on leaving, sending waits for the model.
- Get models page (Hugging Face search, picks, download), other apps' servers (LM Studio, Ollama, address).
- 64K or 128K context by free graphics memory; experts in the PC's memory.
- Qwen4's built-in guessing (`draft-mtp`, 3 at a time), checkpoints every 2,048 tokens, prompt cache.
- Lean requests (`app/src/local_models/relay.rs`): 19 tools sent, the rest through `more_tools`, which also
  finds a tool by a need ("edit film").
- Memory guard (`server.rs`, `watch`): loads again smaller when another program fills the card; not in the
  middle of an answer unless under 350 MiB is free. The chat says why. It also takes the room back when
  1.5 GB more is free than after loading and nothing was asked for a minute (not seen in a real run yet).
- Get models opens on the best pick for this PC (`hub::best_pick`, a star), offers the version that was tried
  (`tuned_version`) and uses the tried settings for it.
- Every open model has its maker's logo wherever a chat shows one (`logos::chat_logo`, `chat_mark`).
- `warm.rs`: the model's files are read into memory while it loads.
- Plan mode is OpenCode's real one (`mode_option` in `bhippi-adapters`).

## Seen working in real chats

- Bug fix, a word found in a long file, plan mode without changes, eject.
- A plan made, changed on request, carried out with every step ticked, then a step added and ticked.
  2026-12-28, `talks/plan.json`, exit 0.
- The browser in the app (navigate, read, picture: it found that example.com has no heading any more) and a
  sub-chat started, awaited and reported (13 lines, right). 2026-12-28, `talks/browser-subchat.json`.
- A drawing made with Bhippi's tools and looked at (3 tries: the file's name rule was not in the tool's
  text, now it is), the phone's tools found switched off and said so, a film project with a title at the
  first try (3 s long). 2026-12-28, 128K context, 11 to 16 tokens a second on a quiet PC.

## Still to do, in order

1. (done) Plans.
2. The outside browser, computer use
   (when switched on), animation, the game engine's status. Fix what fails, write down what cannot work.
3. (done, table below) Speeds of Qwen4. Still: 64K against 128K (`bench.py "64K q8" "128K q8" "128K f16"`).
   An SVG in an answer showed an empty preview (picture talk): look again.
4. LM Studio or an address with a stand-in server (a `llama-server` on another port will do).
5. Mistral 5 Nano: see below. The same talks as Qwen4 (`BHIPPI_SMOKE_MODEL=mistral5nano python live.py talks/plan.json`).
6. For the owner: Qwen4 and Mistral side by side (speeds, tokens, memory, context, real answers).
   Owner, 2026-12-28, their own words: once things are done, each model makes a 3D racing game with good
   graphics, textures and materials from one well written prompt, in `E:\Qwen&Mistral` (a folder each).
   Report: benchmark scores, reading and writing speed, tokens, context used, time, one prompt or several,
   and pictures to compare. The same follow-ups for both. This allows test games for this comparison only.
7. All checks of `docs/HANDOFF.md`, codemap, PLAN.md, mac-plan.md.

## Mistral 5 Nano (Hugging Face: NemoChonk-Nano-95B-A7B-Preview, out since 2026-12-16)

- 95B parameters, 6.7B at work, up to 1M context, reads pictures. Mistral 5 Flash is 422B: far too big here.
- Version: Unsloth's `UD-Q2_K_XL`, 35.7 GB. The four-bit ones take 50 GB, more than Windows leaves free.
  IQ2 and IQ3 versions have an open bug (llama.cpp issue 35179).
- Needs llama.cpp from b13465 on. The release its makers recommend is b13368, so `get_engine(true, ..)` takes
  the newest build when a model does not load. b13749 is in `~/.cache/bhippi/engine-try` for `bench.py`.
- Downloaded whole on 2026-12-28 (38.3 GB, with its parts for pictures and for guessing).
- Its guessing part is a file of its own (`mtp-...gguf`): fetched and used by itself (`Files::guesser`).
- `bench.py` "nano", "nano none", "nano mtp", "nano mtp cpu", "nano mtp moe", "nano 32K", "nano ub512".
- Reasoning effort: low, high or max; `medium` is an error in its template.

## Speeds of Qwen4 (RTX 3080 10 GB, 64K, 4,250 tokens read, 2026-12-28)

| Settings | Reads, tokens/s | Writes prose | Writes code |
|---|---|---|---|
| First of all, before this work | 71 | 2.6 | 2.6 |
| Mapped files, 2 guesses | 167 to 190 | 11 to 12 | 11 to 13 |
| Held in pinned memory (`-lm none`), 2 guesses | 452 to 648 | 12.2 to 12.9 | 12.5 to 13.1 |
| The same, 3 guesses (now used) | 505 | 12.9 | 15.6 |
| The same, 12 threads | 641 | 11.8 | 14.0 |
| The same, batches of 512 / 2048 | 419 / 620 | 12.2 / 7.6 | 15.1 / 8.7 |

Look first whether the video chat's tests run (`crash_tests`, `bhippi_film`, `run`): beside them it writes
3 to 8 tokens a second.

The first three rows were beside other chats' work. On a quiet PC, 3 guesses, held in memory, fitted so that
1.9 GB of the card stays free: 64K 759 / 18.6 / 22.2, **128K (cache at 8 bits) 750 / 13.5 / 20**.

## Speeds of Mistral 5 Nano (same card, quiet PC, 2026-12-28)

| Settings | Reads | Prose | Code | Least free, MiB |
|---|---|---|---|---|
| The engine's own split, batches of 1024 | 118 to 138 | 1.8 | 1.8 | 3,209 |
| Its own split, batches of 256 | 167 to 187 | 3.4 to 12 | 3.4 to 12.8 | 2,370 |
| All but the experts on the card, 64K, batches of 1024 | 468 | 13.5 | 13.3 | 1,728 |
| **The same, 128K at 8 bits, batches of 512 (used)** | 345 | 12.2 to 12.9 | 13.3 | 1,755 to 1,825 |
| The same without reading on the card (`--no-op-offload`), 64K | 88 | 11.7 | 12.3 | 1,445 to 2,734 |
| With its guessing part, on the card or beside it | 228 / 384 | 2.8 / 4.1 | 4.4 / 8.2 | 1,214 / 1,630 |

Its scratch memory is big (5.3 GB when split), so the engine's own fitting put nothing on the card. The steps
are in `local_models.rs` (`Step`). 12 and 16 threads were slower than 8.

## Found on the way

- `-lm none` needs the whole model in the PC's memory: used when 9 GB stay free (`can_hold`), else `warm.rs`.
- Working notes (harness H3.1) started after any turn of 2 minutes; for models on this PC now after 10.

- The model ran with below-normal priority: any compiler pushed it aside. Now `Job::hold_front`.
- Its files were read from the disk during the first answer. Now `warm.rs` reads them while it loads.

## How to test

Build `bhippi` and `bhippi-fake-agent`, then from this folder:

    python live.py talks/plan.json

It opens the test app silently with its own profile, talks to the model and writes pictures, requests, the
server's log and `live.txt` to `D:/BhippiBuild/local-models/live`. Not while compiling or while another
program uses the card: the speeds would mean nothing. Leave 1.5 GB of graphics memory free.

## Cleaning drive C (owner, 2026-12-28)

Done: 204 GB of MangaVox build output and 55 GB of test copies (originals checked on drive E); C went from 104
to about 300 GB free. Kept, for the owner to decide: about 42 GB of other chats' folders in
`%TEMP%/claude/s` that hold films, song pictures, reference clips and a copy of Bhippi's database.
