#!/usr/bin/env python3
"""Build a compact Kaikki/Wiktionary English SQLite pack (kaikki-en.db.gz)
compatible with src-tauri/src/dict/kaikki.rs.

Usage:
  python3 scripts/build-kaikki.py --jsonl kaikki.org-dictionary-English.jsonl --out kaikki-en.db --limit 100000
"""

import argparse
import gzip
import hashlib
import json
import os
import sqlite3
import time


def build_kaikki_db(jsonl_path: str, out_path: str, limit: int):
    t0 = time.perf_counter()
    merged = {}
    with open(jsonl_path, "r", encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            obj = json.loads(line)
            if obj.get("lang_code") not in (None, "en"):
                continue
            word = (obj.get("word") or "").strip()
            if not word or not word.isascii():
                continue
            wl = word.lower()
            entry = merged.get(wl)
            if entry is None:
                if limit > 0 and len(merged) >= limit:
                    continue
                entry = {"word": word, "ipa": "", "etymology": "", "senses": []}
                merged[wl] = entry
            if not entry["ipa"]:
                for snd in obj.get("sounds") or []:
                    ipa = (snd.get("ipa") or "").strip()
                    if ipa:
                        entry["ipa"] = ipa
                        break
            if not entry["etymology"]:
                etym = (obj.get("etymology_text") or "").strip()
                if etym:
                    entry["etymology"] = etym[:280]
            pos = (obj.get("pos") or "").strip()
            for sense in (obj.get("senses") or [])[:4]:
                glosses = sense.get("glosses") or []
                if not glosses:
                    continue
                gloss = str(glosses[0]).strip()
                if not gloss:
                    continue
                examples = [
                    str(ex.get("text", "")).strip()
                    for ex in (sense.get("examples") or [])[:2]
                    if ex.get("text")
                ]
                synonyms = [
                    str(s.get("word", "")).strip()
                    for s in (sense.get("synonyms") or [])[:5]
                    if s.get("word")
                ]
                if len(entry["senses"]) < 8:
                    entry["senses"].append(
                        {
                            "pos": pos,
                            "gloss": gloss,
                            "examples": examples,
                            "synonyms": synonyms,
                        }
                    )

    if os.path.exists(out_path):
        os.remove(out_path)
    conn = sqlite3.connect(out_path)
    conn.execute("PRAGMA page_size = 4096;")
    conn.execute("PRAGMA journal_mode = OFF;")
    conn.execute("PRAGMA synchronous = OFF;")
    conn.executescript(
        """
        CREATE TABLE entries (
            word_lower TEXT PRIMARY KEY NOT NULL,
            word TEXT NOT NULL,
            ipa TEXT NOT NULL DEFAULT '',
            etymology TEXT NOT NULL DEFAULT '',
            senses_json TEXT NOT NULL DEFAULT '[]'
        ) WITHOUT ROWID;
        CREATE TABLE meta (
            key TEXT PRIMARY KEY NOT NULL,
            value TEXT NOT NULL
        ) WITHOUT ROWID;
        """
    )

    rows = [
        (wl, e["word"], e["ipa"], e["etymology"], json.dumps(e["senses"], ensure_ascii=False))
        for wl, e in sorted(merged.items())
        if e["senses"]
    ]
    conn.executemany(
        "INSERT INTO entries (word_lower, word, ipa, etymology, senses_json) VALUES (?, ?, ?, ?, ?)",
        rows,
    )
    conn.executemany(
        "INSERT INTO meta (key, value) VALUES (?, ?)",
        [
            ("schema_version", "1"),
            ("entry_count", str(len(rows))),
            ("source", "Kaikki/Wiktionary"),
        ],
    )
    conn.commit()
    conn.execute("VACUUM;")
    conn.close()

    gz_path = out_path + ".gz"
    with open(out_path, "rb") as fin, open(gz_path, "wb") as raw_out:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw_out, compresslevel=9, mtime=0) as fout:
            while True:
                chunk = fin.read(1 << 20)
                if not chunk:
                    break
                fout.write(chunk)

    sha = hashlib.sha256()
    with open(gz_path, "rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            sha.update(chunk)
    print(
        f"BUILT {out_path} entries={len(rows)} "
        f"raw={os.path.getsize(out_path)/1024/1024:.2f}MB "
        f"gz={os.path.getsize(gz_path)/1024/1024:.2f}MB "
        f"sha256={sha.hexdigest()} elapsed={time.perf_counter()-t0:.2f}s"
    )


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--jsonl", required=True)
    p.add_argument("--out", default="kaikki-en.db")
    p.add_argument("--limit", type=int, default=100000)
    args = p.parse_args()
    build_kaikki_db(args.jsonl, args.out, args.limit)


if __name__ == "__main__":
    main()
