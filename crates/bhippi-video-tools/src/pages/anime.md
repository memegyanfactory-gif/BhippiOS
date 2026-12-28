Anime, manga and films made of still pictures

- A still needs a camera. Slow push: scale=[1.05, 1.15]. Pan over a tall or wide picture: fit=fill with focus_y=[0.1, 0.9] or x=[-0.08, 0.08] at scale=1.2. One direction a shot, and the next shot carries it on.
- Anime holds. A strong picture stands for 2 to 4 s with hardly any movement, then three or four at 6 to 12 frames each. That contrast is the rhythm.
- Hits: the first 2 or 3 frames white or turned dark (a layer with light=3 for 2f, layer_add), shake=0.5 fading over 10 frames, the sound on the same frame.
- Speed: many drawings are shown for 2 or 3 frames each. Bring a row of pictures in with clip_add source=[…] length=2f.
- Depth out of one picture: cut the figure out (picture tools: roto, depth_map), lay it on overlay above its background, and let the two move differently: background scale=[1.1, 1.15], figure scale=[1, 1.12].
- Manga pages: go from panel to panel in reading order (Japanese pages from right to left), a panel fills the picture, speech is read in its bubble or spoken, not both at once for long.
- Look: glow=0.3 on lights, leak for warm evenings, grain=0.15, vignette=0.3. Blend add for sparks, fire and light.
- Sound does half of it: wind, steps, cloth, then sudden silence before the hit.
