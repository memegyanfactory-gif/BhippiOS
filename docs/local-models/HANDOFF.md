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
- Qwen4's built-in guessing (`draft-mtp`, 2 at a time), checkpoints every 2,048 tokens, prompt cache.
- Lean requests (`app/src/local_models/relay.rs`): 19 tools sent, the rest through `more_tools`, which also
  finds a tool by a need ("edit film").
- Memory guard (`server.rs`, `watch`): loads again smaller when another program fills the card; not in the
  middle of an answer unless under 350 MiB is free. The chat says why.
- `warm.rs`: the model's files are read into memory while it loads.
- Plan mode is OpenCode's real one (`mode_option` in `bhippi-adapters`).

## Seen working in real chats

- Bug fix, a word found in a long file, plan mode without changes, eject.
- A plan made, then changed on request (one part swapped, a step added). 2026-12-28.

## Still to do, in order

1. Carrying a plan out with its steps ticked, adding a step (`talks/plan.json`).
2. First-answer speed with `warm.rs`; before: 51 tokens a second read cold, 220 to 248 warm.
3. `talks/browser-subchat.json`, `picture.json`, `phone-film.json`; then the outside browser, computer use
   (when switched on), animation, the game engine's status. Fix what fails, write down what cannot work.
4. A real small download through Get models; LM Studio or an address with a stand-in server.
5. Mistral 5 Nano, or Mistral 5 if it fits a 10 GB card with 64 GB of memory (owner, 2026-12-28): check on
   Hugging Face that it exists, its size and context; download; same tests as Qwen4. Speed matters most.
6. For the owner: Qwen4 and Mistral side by side (speeds, tokens, memory, context, real answers).
7. Why the live run ended with exit code 1. All checks of `docs/HANDOFF.md`, codemap, PLAN.md, mac-plan.md.

## How to test

Build `bhippi` and `bhippi-fake-agent`, then from this folder:

    python live.py talks/plan.json

It opens the test app silently with its own profile, talks to the model and writes pictures, requests, the
server's log and `live.txt` to `D:/BhippiBuild/local-models/live`. Not while compiling or while another
program uses the card: the speeds would mean nothing. Leave 1.5 GB of graphics memory free.

## Cleaning drive C (owner, 2026-12-28)

Leftover chat files in the user's Temp folder (`claude/s`). Only folders of chats that are not the video
timeline chat or this one, and nothing that holds real work.
