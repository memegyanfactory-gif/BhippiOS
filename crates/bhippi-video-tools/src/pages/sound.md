Sound: half of the video

Order of work: voice first, then music under it, then effects, then the whole.

- Levels against each other, in LUFS as video_hear shows them: voice about -16, music under a voice -28 to -24, music alone -18 to -14, effects between them so that they are felt and not noticed. The voice should stand 6 to 12 LU above the rest.
- volume=1 is as recorded, 0.5 is 6 dB less, 2 is 6 dB more.
- sound_duck track=music by=9 lets the music step back while somebody speaks and come back after.
- video_set loudness=-14 brings the finished file to what video sites expect; peaks are kept under the limit then.
- Every sound begins and ends softly: fade_in=2f fade_out=4f on effects, 1 to 2 s at the end of music. A hard end sounds like a mistake.
- Music should end, not stop: put its last bar at the end of the picture (video_hear names the bars), or let it fade over the last shot.
- Silence works. Half a second without music before a strong moment makes it stronger.
- No room is quite silent. Under quiet scenes lay a quiet sound of the place (water, wind, birds) at volume=0.2 to 0.4.
- Put an effect where something is seen to happen, to the frame; a hit goes on the first frame of the new shot.
- Two voices at once cannot be followed, and two pieces of music clash, except in a crossfade of 1 to 2 s.

Listen afterwards: video_hear says where the voice drowns, where it is silent and where it is too loud.
