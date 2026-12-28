Titles

- Few words. Up to 6 on a title, 2 lines at most. Long text belongs to the voice or the subtitles.
- Long enough to read twice: about 0.4 s plus 1 s for every 20 letters, and 1.5 s at least for a name.
- size is the height of the letters in percent of the picture's height: 8 to 14 for a film title, 5 to 7 for a line, 4 to 5 for a lower third. x and y are the middle of the text, 0 to 1. Stay between 0.05 and 0.95.
- One typeface and at most two weights in a video. weight=300 with spacing=0.2 looks calm and wide, weight=800 loud and close.
- White reads on most pictures. On bright ones darken the shot under it (key_set light=-0.6) rather than adding a box.
- One accent colour for the whole video, taken from the footage.
- Styles: track for film titles, rise for a line that comes in, type for places and dates, lower for names and jobs, pop for phones, fade when unsure, still for what has its own keyframes.
- A second, smaller line: sub="A film by the lake".
- Bring a title in when the picture is calm, 6 to 12 frames after the cut, and take it out before the next one.
- Keep it off faces. Leave the lower fifth to the subtitles.

title_add "DUSK CAMP" at=0:31 length=3.5s style=track size=11
title_add "Mira Solberg" sub="Guide" at=0:06 length=3s style=lower
