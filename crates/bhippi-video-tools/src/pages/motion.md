Movement

- scale=[1, 1.08] moves from the start of a clip to its end. With times: scale=[[0, 1], [12f, 1.3, snap], [3s, 1.3], [3.5s, 1, smooth]]. The word behind a value says how it gets there (topic=eases).
- key_set CLIP at=0:05 x=0.2 adds a keyframe at a time of the video, key_remove CLIP what=x takes them away.
- Slow things: smooth. Things that come in: out or snap. Things that leave: in. Machines: steady. Playful: spring.
- What moves on in the next shot moves in the same direction.
- Things come in over 8 to 16 frames and leave in 6 to 10.
- Many at once: clip_set where="track=overlay" scale=[[0, 0], [10f, 1, spring]] lets all of them pop in; motion_add where="track=overlay" x=0.3*cos(6*t) y=0.3*sin(6*t) delay=0.05*n lets them circle, each a little later than the one before.
- A wall of pictures: clip_add source=[a, b, c, d, e, f] grid=3x2 every=3f length=4s.
- Speed: speed_set CLIP 0.5, or a ramp: key_set CLIP at=0:02 speed=1, then at=0:02.4 speed=0.25.
- Effects move too: effect_add CLIP blur amount=[1, 0] brings a picture into focus, spot radius=[0.6, 0.15] closes in.
- A group moves as one when it is a comp: comp_make "Card" clip=[a, b, c], then set scale and x on the one clip that is left.

Look afterwards with video_look what=movement at=CLIP: arrows show where things go and how evenly.
