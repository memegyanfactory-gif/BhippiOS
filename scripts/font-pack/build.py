"""Builds Bhippi's font pack from a checkout of github.com/google/fonts.

    python build.py <google/fonts folder> <out.pack> [--jobs N]

Needs `zstandard`. One file, little endian:
    b"BHFONTS1", u32 length of the index, the index (zstd, JSON), the families.
Each family is one zstd frame: its font files and its licence, one after the other.
The fonts are not changed. Families over BIG bytes (mostly Chinese, Japanese and
Korean) are named in the index with `at` null: they are not in this pack.
"""
import argparse, csv, hashlib, json, os, re, struct, subprocess
from concurrent.futures import ProcessPoolExecutor

import zstandard

BIG = 6_000_000
LICENCES = {"ofl": ("OFL-1.1", "OFL.txt"), "apache": ("Apache-2.0", "LICENSE.txt")}


def squeeze(data):
    # A window of 8 MB: every family fits, and so does any reader's memory.
    p = zstandard.ZstdCompressionParameters.from_level(22, window_log=23, source_size=len(data))
    return zstandard.ZstdCompressor(compression_params=p).compress(data)


def words(text, key):
    return list(dict.fromkeys(re.findall(rf'^\s*{key}: "([^"]+)"', text, re.M)))


def family(folder, short, tags):
    text = open(f"{folder}/METADATA.pb", encoding="utf8").read()
    name = words(text, "name")[0]
    files = []
    for block in re.findall(r"^fonts \{(.*?)^\}", text, re.M | re.S):
        file = words(block, "filename")[0]
        if os.path.isfile(f"{folder}/{file}") and file not in [f["file"] for f in files]:
            files.append({
                "file": file,
                "style": words(block, "style")[0],
                "weight": int(re.search(r"weight: (\d+)", block).group(1)),
                "size": os.path.getsize(f"{folder}/{file}"),
            })
    axes = {}
    for block in re.findall(r"^axes \{(.*?)^\}", text, re.M | re.S):
        low, high = (float(re.search(rf"{k}: ([-\d.]+)", block).group(1)) for k in ("min_value", "max_value"))
        axes[words(block, "tag")[0]] = [low, high]
    licence, licence_file = LICENCES[short]
    return {
        "name": name,
        "category": [c.lower().replace("_", " ") for c in words(text, "category")],
        "tags": tags.get(name, {}),
        "scripts": [s for s in words(text, "subsets") if s != "menu"],
        "designer": (words(text, "designer") or [""])[0],
        "licence": licence,
        "licence_file": licence_file,
        "axes": axes,
        "files": files,
    }


def pack(job):
    folder, info = job
    data = b""
    for f in info["files"]:
        one = open(f"{folder}/{f['file']}", "rb").read()
        f["sha256"] = hashlib.sha256(one).hexdigest()
        data += one
    licence = open(f"{folder}/{info['licence_file']}", "rb").read()
    info["licence_size"] = len(licence)
    return info, squeeze(data + licence)


def main():
    a = argparse.ArgumentParser()
    a.add_argument("fonts"), a.add_argument("out"), a.add_argument("--jobs", type=int, default=4)
    a = a.parse_args()
    tags = {}
    with open(f"{a.fonts}/tags/all/families.csv", encoding="utf8") as f:
        for name, _, tag, score in csv.reader(f):
            # The rest are measures of quality or of an axis, not what a font is like.
            if tag.startswith("/") and not tag.startswith("/Quality") and float(score) >= 25:
                tags.setdefault(name, {})[tag.split("/")[-1].lower()] = round(float(score))
    jobs, index, left_out = [], [], []
    for short in LICENCES:
        for d in sorted(os.listdir(f"{a.fonts}/{short}")):
            folder = f"{a.fonts}/{short}/{d}"
            if not os.path.isfile(f"{folder}/METADATA.pb"):
                continue
            info = family(folder, short, tags)
            if not info["files"] or not os.path.isfile(f"{folder}/{info['licence_file']}"):
                left_out.append(f"{short}/{d}")
            elif sum(f["size"] for f in info["files"]) > BIG:
                index.append(info | {"at": None})
            else:
                jobs.append((folder, info))
    at = 0
    with open(a.out + ".body", "wb") as body, ProcessPoolExecutor(a.jobs) as pool:
        for n, (info, data) in enumerate(pool.map(pack, jobs, chunksize=4)):
            body.write(data)
            index.append(info | {"at": at, "packed": len(data)})
            at += len(data)
            if n % 200 == 0:
                print(n, "of", len(jobs), round(at / 1e6), "MB", flush=True)
    index.sort(key=lambda f: f["name"].lower())
    commit = subprocess.run(["git", "-C", a.fonts, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    head = squeeze(json.dumps({"source": "github.com/google/fonts", "commit": commit, "families": index}, ensure_ascii=False, separators=(",", ":")).encode())
    with open(a.out, "wb") as out, open(a.out + ".body", "rb") as body:
        out.write(b"BHFONTS1" + struct.pack("<I", len(head)) + head)
        while part := body.read(1 << 22):
            out.write(part)
    os.remove(a.out + ".body")
    print("DONE", len(jobs), "families,", sum(len(j[1]["files"]) for j in jobs), "files,", round(os.path.getsize(a.out) / 1e6, 1), "MB, index", len(head), "bytes; only named:", len(index) - len(jobs), "; left out:", left_out)


if __name__ == "__main__":
    main()
