"""Makes the small films the tests read. Needs FFmpeg and numpy; run it only
to change them: `python make.py`.

Every picture carries its own number: eight fields along the top edge, white
is a 1, the lowest bit on the left. A white square lights up and a tone sounds
at every full second, so picture and sound can be compared.
"""
import subprocess
import numpy as np

W, H, COUNT, RATE = 96, 64, 60, 30
HZ = 48_000


def picture(i, w=W, h=H):
    yy, xx = np.mgrid[0:h, 0:w]
    y = (((xx * 2 + yy + i * 5) & 127) + 60).astype(np.uint8)
    for bit in range(8):
        y[: h // 4, bit * w // 8 : (bit + 1) * w // 8] = 235 if (i >> bit) & 1 else 16
    if i % RATE == 0:
        y[h // 2 : h // 2 + 16, w // 2 : w // 2 + 16] = 235
    u, v = np.full((h // 2, w // 2), 128, np.uint8), np.full((h // 2, w // 2), 128, np.uint8)
    # Red at the lower left, blue at the lower right: sides and colours.
    y[-16:, :16], u[-8:, :8], v[-8:, :8] = 81, 90, 240
    y[-16:, -16:], u[-8:, -8:], v[-8:, -8:] = 41, 240, 110
    return y.tobytes() + u.tobytes() + v.tobytes()


def tone(seconds):
    t = np.arange(int(HZ * seconds)) / HZ
    s = np.sin(t * 2 * np.pi * 1000) * ((t % 1.0) < 0.05) * 0.8
    return (np.stack([s, s], 1) * 32767).astype("<i2").tobytes()


def ffmpeg(*args, feed=None):
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *map(str, args)], input=feed, check=True)


open("in.yuv", "wb").write(b"".join(picture(i) for i in range(COUNT)))
open("in.pcm", "wb").write(tone(COUNT / RATE))
raw = lambda rate=RATE: ["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", f"{W}x{H}", "-r", rate, "-i", "in.yuv"]
pcm = ["-f", "s16le", "-ar", HZ, "-ac", 2, "-i", "in.pcm"]
x264 = ["-c:v", "libx264", "-preset", "slow", "-crf", 20, "-g", 15, "-bf", 2, "-pix_fmt", "yuv420p", "-bitexact"]
aac = ["-c:a", "aac", "-b:a", "64k"]

ffmpeg(*raw(), *pcm, *x264, *aac, "numbers.mp4")
ffmpeg("-display_rotation", 90, "-i", "numbers.mp4", "-c", "copy", "-an", "turned.mp4")
ffmpeg("-i", "numbers.mp4", "-c", "copy", "-movflags", "frag_keyframe+empty_moov+default_base_moof", "pieces.mp4")
ffmpeg(*raw(), *pcm, "-vf", "setpts=PTS+0.5/TB", "-fps_mode", "passthrough", *x264, *aac, "late.mp4")
ffmpeg("-i", "late.mp4", "-c", "copy", "-bitexact", "late.mkv")
ffmpeg("-ss", 0.7, "-i", "numbers.mp4", "-c", "copy", "-bitexact", "cut.mp4")
ffmpeg(*raw(), "-vf", "settb=1/90000,setpts='PTS+mod(N,3)*540'", "-fps_mode", "passthrough", *x264,
       "-enc_time_base", "1:90000", "-video_track_timescale", 90000, "-an", "uneven.mp4")
ffmpeg(*raw("30000/1001"), *pcm, *x264, "-aspect", "2:1", "-c:a", "pcm_s16le", "-ar", 8000, "-ac", 1, "tv.mov")
ffmpeg(*raw(), *pcm, "-c:v", "libvpx-vp9", "-crf", 24, "-b:v", 0, "-g", 15, "-c:a", "libopus", "-b:a", "48k", "-bitexact", "numbers.webm")
ffmpeg(*raw(), "-c:v", "libx265", "-x265-params", "log-level=error:keyint=15:bframes=2", "-crf", 20,
       "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-an", "ten.mp4")
ffmpeg(*pcm, *aac, "sound.m4a")
ffmpeg(*raw(), *pcm, *x264, "-c:a", "libopus", "-b:a", "48k", "opus.mp4")
import os
for f in ("in.yuv", "in.pcm"):
    os.remove(f)
