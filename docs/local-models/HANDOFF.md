# Open models: handoff

For whoever continues this work. Updated after every step. The plan with its checkboxes is
`docs/local-models-plan.md`; the project's rules are in `docs/HANDOFF.md`.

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
