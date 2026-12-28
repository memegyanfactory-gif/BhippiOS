How commands are written

  clip_add source=media/lake.mp4 at=0:04 length=3s look=ember

- Values with spaces stand in "quotes", lists in [a, b]. A comp is worked in with in="Fireside"; comp_open makes it the usual place for what follows.
- Times: 4s, 4.5, 12f (frames), 0:20, 00:00:12:12, end, end-1s, playhead, after:lake-1, after:lake-1+12f, marker:"Drop", on:word("fire").
- Lengths can also be to:next, to:end, to:0:20.
- after:lake-1 is a tie: when that clip moves, this one goes with it.
- Clips are named by ID (lake-1) or by what is written on them. selected is what the user has chosen.
- Many at once: where="track=picture and longer than 4s", where="source=lake or canoe", where="has fire". Works in clip_set, clip_trim, clip_remove, clip_copy, speed_set, effect_add and others.
- Sums know n (0, 1, 2 …) and count, and was, the value it has now: volume=was*0.5, at=n*2s, scale=1+0.02*n, text="Step {n+1}".
- Movement: scale=[1, 1.2] from the start of the clip to its end; scale=[[0, 1], [2s, 1.2, snap]] with times of its own, counted from the clip's start. key_set CLIP at=0:05 scale=1.2 adds one more.
- Several titles or clips in one line: text="one|two|three", source=[a, b, c] every=2s, grid=4x3.
- Nothing is ever covered silently: where something lies already, a clip goes on a new layer or the answer says what is in the way. over=true cuts away what is there.
- Whatever has no time given comes after the last picture (films, stills), at 0 (music) or at the playhead (the rest).

If a command is wrong, none of the list is done. The answer names the line, the reason and mostly the right word. dry_run=true only tries.
