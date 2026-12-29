# Open models on this PC — plan

Approved by the owner 2026-12-28. Code: `app/src/local_models.rs` (catalogue, context, what
OpenCode is told), `app/src/local_models/` (`server` loads and ejects, `relay` stands between
OpenCode and the model, `others` talks to LM Studio, Ollama and added addresses),
`crates/bhippi-ui/src/chat_view/local_glow.rs` (the effect).

Rules: never stop a server the owner or another program started; always leave graphics memory
spare (the driver has crashed when full); GPU at most 200 W, short runs; ask before installing.

## 1. Where it stood

- [x] Measured 2026-12-28 on the RTX 3080 10 GB with the old settings (`-ngl 6 --cpu-moe`, 16K),
  with a build running beside it: writing 2.5 to 2.7 tokens/s, reading 71 tokens/s, 61 s for a cold
  1,537-token request.
- [x] The 9.1K starting tokens: OpenCode's own text and skills list 24.6K characters, its tools
  14.1K characters; Bhippi's tools were hidden inside a script tool.

## 2. Real hybrid

- [ ] Every layer on the card, experts in the PC's memory, some on the card when there is room.
- [ ] Before and after speeds of the same request.
- [ ] Expert cache and draft tokens tried; kept only if measured faster.
- [ ] Reading in bigger batches, with the extra graphics memory it takes while it works kept free
  (measured 2026-12-28: the engine's own estimate leaves that part out).

## 3. Context that follows the memory

- [ ] 64K normally, 128K when enough is free, less with a clear message; each model its own most.
- [ ] Bhippi, OpenCode and compaction use the context the server really has.

## 4. Smarter context

- [ ] Short instructions, only the needed tools, Bhippi's tools listed directly: 3K to 4K at the start.
- [ ] Big results cut, with the full copy on disk.
- [ ] Old tool results left out before the chat is summarised (OpenCode 2 no longer does it: Bhippi's
  relay does, a quarter of the context at a time so the model rarely reads the chat again).
- [ ] Big reading jobs go to one sub-chat at a time.
- [ ] One long tool result never takes more than a sixteenth of the context: its start and end stay,
  with a word on how to read the rest.

## 5. In the chat

- [ ] Picking a model loads it, with a loading state; sending waits for it. Leaving ejects it.
- [ ] Calm, minimal and white, only for open models (look approved by the owner 2026-12-28; mockup
  `docs/local-models/index.html`): a small infinity sign while it loads; when ready it sinks into
  the message box, which glows softly once; while it works a faint glow and tiny square pixels
  breathe slowly together. Nothing circles the message box.
- [ ] Reads like a Claude chat (owner, 2026-12-28): thinking, a sentence before each group of steps,
  steps with their real commands and files, clear Markdown answers.
- [ ] Plan mode and the task list work with open models.
- [ ] Every Bhippi tool works with an open model as with Claude or Codex, each shown in a real chat
  (owner, 2026-12-28), and the speed stays:
  - [ ] a film on the timeline
  - [ ] sub-chats
  - [ ] the browser in the app, and one outside it
  - [ ] computer use, when it is switched on
  - [ ] seeing pictures
  - [ ] drawing and animation
  - [ ] the phone emulator
  - [ ] the game engine
  - [ ] finding a tool by what it is for, not only by its name
- [ ] A plan can be changed after it was made (steps added, changed, removed), then carried out with
  each step ticked off in the Tasks list (owner, 2026-12-28).
- [ ] The start screen's composer keeps its buttons in place in a narrow chat (owner, 2026-12-28).
- [ ] Short names and a logo of its own.
- [ ] The ring shows how full the context is; the panel shows context, speeds, graphics memory, state.
- [ ] The user's own `/clear` (every provider) deletes the conversation for good: messages, pasted
  images, the agent's session files and the working notes. An agent's clear only hides them.

## 6. Settings › Providers

- [ ] Download, cancel, load and eject; usable as soon as a download is complete.
- [ ] Get models (owner, 2026-12-28, like LM Studio's): search Hugging Face, picks, logos, facts, which
  version fits this PC, download with progress that goes on where it stopped and is checked against
  its checksum, then use it in a chat; remove it again. Code: `app/src/shell/model_shop.rs`,
  `app/src/local_models/hub.rs`.
- [ ] The engine (llama.cpp's official build) comes by itself when it is missing or too old for a model;
  files the owner put there stay.
- [ ] LM Studio and Ollama found by themselves, any other address can be added.

## 7. Proof

- [ ] Qwen4 with files, editing, commands, browser, sub-chats, pictures and `more_tools`; a list of
  what it cannot do.
- [ ] All project checks.

## 8. Any model, every tool (owner, 2026-12-28)

"If a user tries another local LLM and downloads it directly through our software, it should run perfectly with
all the tool calls, very fast and token efficient ... use and interact with the chat, with the orchestration, with
everything ... better than any Ollama or LLM chats."

- [ ] Each model watched at work with every kind of tool; every failed or wasted call has its cause fixed.
- [ ] A list of tool calls per model: tried, right at the first try, repaired, failed.
- [ ] A model that is in no list of Bhippi's, downloaded with Get models, passes the same talks.
- [ ] The Orchestrator and sub-chats work with open models.
- [ ] Speed and tokens of the same request beside the engine's defaults and, where installed, Ollama or LM Studio.
- [ ] Phone tools on from the start for every provider, not only after the Mobile pane was opened.

## 9. Every panel through tool calls (owner, 2026-12-28)

"The AI should be able to use any panel ... internally through tool calls", for open models and for Claude, Codex and
the others alike, without the user opening anything first and without many tokens (unlisted tools through `more_tools`).

- [ ] A table: each panel, what a user can do there, which tool does it, what is missing or switched off.
- [ ] What is missing is built, small, behind `more_tools`.
- [ ] Each panel used in a real chat with each open model.
- [ ] Terminals: an agent can start, use and read them, the user's own tabs too (owner, 2026-12-28: "make sure it
  can use the terminals and read the terminals properly"; before, their text was kept from agents on purpose). Only
  tabs of the chat's own project; running, typing and stopping follow the chat's permission mode.

## Real chats with each model, 2026-12-28 and 29

Nine talks each, in the app (`docs/local-models/talks`, run by `talks.sh`; every call listed by `calls.py`).

Gemma 3 4B, in no list of Bhippi's, was downloaded and added by the app and did the same talks: calls work since its
own marks are used, but it is too weak for most of them (sub-chats, films and pictures not done, things claimed that
were not). It showed the need for the guard against going in circles (`tell_repeats`).

| Talk | Qwen4 | Mistral 5 Nano |
|---|---|---|
| panels, terminals | done, 0 failed | done, 0 failed (152 s) |
| files | done | done, 0 failed (438 s) |
| orchestrate (sub-chats) | done | done, 0 failed (586 s) |
| live (list, table, timer) | done | done, 0 failed (131 s) |
| web | done | done, 0 failed (106 s) |
| phone and film | done | done, 2 failed and put right (557 s) |
| picture | done, 3 failed and put right | done, 0 failed (271 s) |
| small car game | game runs; still testing it when 900 s were over | done, 1 failed (822 s) |
| animation | done, 1 failed (876 s) | done, 2 failed (over the 900 s, finished in the next turn) |

Causes put right: no limit on thinking; browser calls for one tab ran into each other; keys could not be held; a
local file refused without saying how to serve it; a drawing's own .png refused as `export`; two false alarms of the
check after an answer; `export` as a drawing command, `video_frames` on a video project and a dry run of a new video
now name the right way.

- [ ] A timer that counts down (`chat_timer` is a stopwatch only): both models were asked for "a timer of one minute".

## After 0.1.45: "Open Models isn't installed" (owner, 2026-12-29)

A trial (`--smoke`) had updated OpenCode by itself. Started from the packaged Claude app, that removed the user's
copy from the real `%APPDATA%\npm` and put the new one where only that app sees it. The installed Bhippi lost it.

- [x] A trial never replaces the CLIs of this PC (`may_replace_programs`). In 0.1.46; six trials ran on 2026-12-29 and `opencode` and `claude` are still where they were.
- [x] Without OpenCode the chat, the picker and Get models all name it and lead to its Install button. Picture 2026-12-29 of a PC without OpenCode: one notice with Check again and Get OpenCode. The picker's own panel was not photographed.
- [x] The model's own message and the provider's never lie on each other (screen `chat-open-model-missing`). Pictures 2026-12-29, both cases: one message each.
- [ ] A CLI installed while Bhippi runs is found at the next look at its window (`needs_redetect`).
- [x] Checked in the installed app, not only in a trial: OpenCode and Claude Code found, a chat with an open model answers. 0.1.46 installed 2026-12-29 11:01, its known list is Qwen4 and Mistral; an exact copy of the installed file read a file and answered with Mistral (98 s) and Qwen4 (28 s). Not clicked through by hand: computer use is off.
- [x] Open Models lists only models that are on this PC or that another program offers, made by Bhippi (`offered`), never OpenCode's online ones. Picture 2026-12-29: only Qwen4 and Mistral, both on this PC; test `only_models_that_are_here_are_offered`.
- [x] An account whose sign-in ended hands the message to the next account and says that it needs a sign-in (`login_now`). Test `a_known_sign_in_that_ended_hands_the_message_to_the_next_account`.
- [x] New files over 10 MB stay out of code snapshots: Manga VOX's 1.9 GB of renders cost 20 s before every message (`leave_out_big`). Changed after a review: up to 200 MB of new files are saved, over that the largest stay out and a restore names what it cannot put back. Test `a_mass_of_big_new_files_is_left_out_and_a_restore_says_what_it_misses`; not yet seen in the owner's Manga VOX folder.
- [x] A chat cannot be started with another agent's model (`anothers_model`; it happened on 2026-12-21). Test `a_model_of_another_agent_is_refused_and_unknown_names_are_not`.
- [x] Every provider and account tried with a real message. 2026-12-29: two Claude and two Codex accounts, OpenCode and Antigravity answered; Claude's Default is signed out, one Codex account is used up until 13 January; Gemini, Grok and Kimi (switched off) start and ask for a sign-in.

## Reports on a run (owner, 2026-12-29: "a detailed report in a web HTML panel", also for other open models)

- [x] `scripts/model-report.py` makes one HTML page of an open model's chat: time, tokens, how full its memory was, every answer, what failed. It only reads, so the chat may be running. `--list` shows the chats. (Made and looked at for Mistral 5 Nano: `docs/model-runs/mistral5nano.html`, 103 answers, 146 tool calls.)
- The story, the mistakes and how far each step got are written by hand in `docs/model-runs/<model>.notes.json`; without that file the page has the numbers alone. Times in it are minutes from the prompt.
- [ ] The final report on Mistral 5 Nano, when its run is over.
