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

## 3. Context that follows the memory

- [ ] 64K normally, 128K when enough is free, less with a clear message; each model its own most.
- [ ] Bhippi, OpenCode and compaction use the context the server really has.

## 4. Smarter context

- [ ] Short instructions, only the needed tools, Bhippi's tools listed directly: 3K to 4K at the start.
- [ ] Big results cut, with the full copy on disk.
- [ ] Old tool results left out before the chat is summarised (OpenCode 2 no longer does it: Bhippi's
  relay does, a quarter of the context at a time so the model rarely reads the chat again).
- [ ] Big reading jobs go to one sub-chat at a time.

## 5. In the chat

- [ ] Picking a model loads it, with a loading state; sending waits for it. Leaving ejects it.
- [ ] Calm, minimal and white, only for open models (look approved by the owner 2026-12-28; mockup
  `docs/local-models/index.html`): a small infinity sign while it loads; when ready it sinks into
  the message box, which glows softly once; while it works a faint glow and tiny square pixels
  breathe slowly together. Nothing circles the message box.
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
