#!/usr/bin/env python3
import argparse
import csv
import gzip
import hashlib
import os
import re
import sqlite3
import time

CORE_SHORT_AND_IRREGULAR = {
    "a", "i", "an", "am", "as", "at", "be", "by", "do", "go", "he", "if", "in",
    "is", "it", "me", "my", "no", "of", "on", "or", "ox", "so", "to", "up", "us",
    "we", "act", "add", "age", "ago", "aid", "aim", "air", "all", "and", "any",
    "app", "are", "arm", "art", "ash", "ask", "ate", "bad", "bag", "ban", "bar",
    "bat", "bay", "bed", "bee", "beg", "bet", "bid", "big", "bin", "bit", "bow",
    "box", "boy", "bud", "bug", "bus", "but", "buy", "cab", "can", "cap", "car",
    "cat", "cop", "cow", "cry", "cup", "cut", "dad", "dam", "day", "den", "dew",
    "did", "die", "dig", "dim", "dip", "dog", "dot", "dry", "dub", "due", "dug",
    "ear", "eat", "egg", "ego", "end", "era", "eve", "eye", "fan", "far", "fat",
    "fax", "fed", "fee", "few", "fig", "fin", "fit", "fix", "flu", "fly", "foe",
    "fog", "for", "fox", "fry", "fun", "fur", "gap", "gas", "gay", "gem", "get",
    "gin", "god", "got", "gum", "gun", "gut", "guy", "gym", "had", "ham", "has",
    "hat", "hay", "hen", "her", "hew", "hid", "him", "hip", "his", "hit", "hob",
    "hog", "hop", "hot", "how", "hub", "hue", "hug", "hum", "hut", "ice", "icy",
    "ill", "imp", "ink", "inn", "ion", "its", "ivy", "jam", "jar", "jaw", "jay",
    "jet", "job", "jog", "jot", "joy", "jug", "key", "kid", "kin", "kit", "lab",
    "lad", "lag", "lap", "law", "lax", "lay", "lea", "led", "leg", "let", "lid",
    "lie", "lip", "lit", "log", "lot", "low", "mad", "man", "map", "mar", "mat",
    "maw", "may", "men", "met", "mid", "mix", "mob", "mod", "mom", "mop", "mow",
    "mud", "mug", "nab", "nag", "nap", "nay", "net", "new", "nil", "nip", "nit",
    "nod", "nor", "not", "now", "nun", "nut", "oak", "oar", "oat", "odd", "ode",
    "off", "oft", "ohm", "oil", "old", "one", "opt", "orb", "ore", "our", "out",
    "ova", "owe", "owl", "own", "pad", "pal", "pan", "par", "pat", "paw", "pay",
    "pea", "peg", "pen", "pep", "per", "pet", "pew", "pie", "pig", "pin", "pit",
    "ply", "pod", "pop", "pot", "pow", "pro", "pry", "pub", "pug", "pun", "pup",
    "pus", "put", "rag", "ram", "ran", "rap", "rat", "raw", "ray", "red", "ref",
    "rep", "rib", "rid", "rig", "rim", "rip", "rob", "rod", "roe", "rot", "row",
    "rub", "rug", "rum", "run", "rut", "rye", "sac", "sad", "sag", "sap", "sat",
    "saw", "sax", "say", "sea", "see", "set", "sew", "sex", "she", "shy", "sin",
    "sip", "sir", "sit", "six", "ski", "sky", "sly", "sob", "sod", "son", "sop",
    "sot", "sow", "soy", "spa", "spy", "sty", "sub", "sue", "sum", "sun", "sup",
    "tab", "tag", "tan", "tap", "tar", "tat", "tax", "tea", "ten", "the", "thy",
    "tic", "tie", "tin", "tip", "toe", "tog", "tom", "ton", "too", "top", "tot",
    "tow", "toy", "try", "tub", "tug", "two", "urn", "use", "van", "vat", "vet",
    "vex", "via", "vie", "vow", "wad", "wag", "wan", "war", "was", "wax", "way",
    "web", "wed", "wee", "wet", "who", "why", "wig", "win", "wit", "woe", "wok",
    "won", "woo", "wow", "wry", "yak", "yam", "yap", "yaw", "yea", "yen", "yes",
    "yet", "yew", "yin", "yip", "yon", "you", "zag", "zap", "zen", "zig", "zip",
    "zoo",
}

TAG_PRIORITY_RE = re.compile(r"\b(zk|gk|cet4|cet6|ky|toefl|ielts|gre)\b")
EXCHANGE_FORM_TYPES = {"p", "d", "i", "3", "r", "t", "s"}


def parse_int(val: str) -> int:
    if not val:
        return 0
    try:
        return int(val)
    except ValueError:
        return 0


def compute_rank_key(row: dict) -> tuple:
    word = row["word"].strip()
    wlow = word.lower()
    if not row.get("translation", "").strip():
        return (9, 9, 9999999, 9999999, word)

    is_core_short = 0 if wlow in CORE_SHORT_AND_IRREGULAR else 1
    oxford = parse_int(row.get("oxford", ""))
    collins = parse_int(row.get("collins", ""))
    has_exam_tag = 1 if TAG_PRIORITY_RE.search(row.get("tag", "")) else 0
    bnc = parse_int(row.get("bnc", ""))
    frq = parse_int(row.get("frq", ""))
    is_single_word = 0 if (" " not in word and word.isascii()) else 1

    if is_core_short == 0:
        tier = 0
    elif oxford == 1 or collins >= 1 or has_exam_tag == 1:
        tier = 1
    elif (bnc > 0 or frq > 0) and is_single_word == 0:
        tier = 2
    elif bnc > 0 or frq > 0:
        tier = 3
    elif is_single_word == 0:
        tier = 4
    else:
        tier = 5

    eff_bnc = bnc if bnc > 0 else 999999
    eff_frq = frq if frq > 0 else 999999
    return (tier, -collins, -oxford, -has_exam_tag, min(eff_bnc, eff_frq), (eff_bnc + eff_frq) // 2, len(word), wlow)


def parse_exchange(word: str, exchange: str):
    if not exchange:
        return
    wlow = word.strip().lower()
    for part in exchange.split("/"):
        if ":" not in part:
            continue
        code, val = part.split(":", 1)
        code = code.strip()
        val = val.strip().lower()
        if not val or val == wlow:
            continue
        if code in EXCHANGE_FORM_TYPES:
            yield (val, wlow, code)
        elif code == "0":
            yield (wlow, val, "0")


def build_db(csv_path: str, out_path: str, limit: int):
    t0 = time.perf_counter()
    rows = []
    with open(csv_path, "r", encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            if row.get("word", "").strip() and row.get("translation", "").strip():
                rows.append(row)

    rows.sort(key=compute_rank_key)
    selected = rows[:limit] if limit > 0 else rows

    selected_lower = {r["word"].strip().lower() for r in selected}
    all_by_lower = {}
    for r in rows:
        wl = r["word"].strip().lower()
        if wl not in all_by_lower:
            all_by_lower[wl] = r

    extra_lemmas = []
    for r in selected:
        for _, lemma, _ in parse_exchange(r["word"], r.get("exchange", "")):
            if lemma not in selected_lower and lemma in all_by_lower:
                selected_lower.add(lemma)
                extra_lemmas.append(all_by_lower[lemma])

    if limit > 0 and extra_lemmas:
        keep_count = max(0, limit - len(extra_lemmas))
        selected = selected[:keep_count] + extra_lemmas

    if os.path.exists(out_path):
        os.remove(out_path)

    conn = sqlite3.connect(out_path)
    conn.execute("PRAGMA page_size = 4096;")
    conn.execute("PRAGMA journal_mode = OFF;")
    conn.execute("PRAGMA synchronous = OFF;")
    conn.execute("PRAGMA temp_store = MEMORY;")

    conn.executescript(
        """
        CREATE TABLE entries (
            word_lower TEXT PRIMARY KEY NOT NULL,
            word TEXT NOT NULL,
            phonetic TEXT NOT NULL DEFAULT '',
            translation TEXT NOT NULL DEFAULT '',
            definition TEXT NOT NULL DEFAULT '',
            pos TEXT NOT NULL DEFAULT '',
            collins INTEGER NOT NULL DEFAULT 0,
            oxford INTEGER NOT NULL DEFAULT 0,
            tag TEXT NOT NULL DEFAULT '',
            bnc INTEGER NOT NULL DEFAULT 0,
            frq INTEGER NOT NULL DEFAULT 0,
            exchange TEXT NOT NULL DEFAULT ''
        ) WITHOUT ROWID;

        CREATE TABLE word_forms (
            form_lower TEXT NOT NULL,
            lemma_lower TEXT NOT NULL,
            rel TEXT NOT NULL DEFAULT '',
            PRIMARY KEY (form_lower, lemma_lower)
        ) WITHOUT ROWID;

        CREATE TABLE meta (
            key TEXT PRIMARY KEY NOT NULL,
            value TEXT NOT NULL
        ) WITHOUT ROWID;
        """
    )

    seen_entries = set()
    entry_batch = []
    for r in selected:
        word = r["word"].strip()
        wlow = word.lower()
        if wlow in seen_entries:
            continue
        seen_entries.add(wlow)
        entry_batch.append(
            (
                wlow,
                word,
                r.get("phonetic", "").strip(),
                r.get("translation", "").strip(),
                r.get("definition", "").strip(),
                r.get("pos", "").strip(),
                parse_int(r.get("collins", "")),
                parse_int(r.get("oxford", "")),
                r.get("tag", "").strip(),
                parse_int(r.get("bnc", "")),
                parse_int(r.get("frq", "")),
                r.get("exchange", "").strip(),
            )
        )

    dedup_forms = {}
    for r in rows:
        ex = r.get("exchange", "").strip()
        if not ex:
            continue
        for form, lemma, code in parse_exchange(r["word"], ex):
            if lemma in seen_entries and form != lemma:
                dedup_forms.setdefault((form, lemma), code)

    entry_batch.sort(key=lambda x: x[0])
    form_batch = sorted((f, l, c) for (f, l), c in dedup_forms.items())

    conn.executemany(
        """
        INSERT OR IGNORE INTO entries
        (word_lower, word, phonetic, translation, definition, pos, collins, oxford, tag, bnc, frq, exchange)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        entry_batch,
    )
    conn.executemany(
        "INSERT OR IGNORE INTO word_forms (form_lower, lemma_lower, rel) VALUES (?, ?, ?)",
        form_batch,
    )
    conn.executemany(
        "INSERT INTO meta (key, value) VALUES (?, ?)",
        [
            ("schema_version", "1"),
            ("entry_count", str(len(seen_entries))),
            ("form_count", str(len(form_batch))),
            ("source", "ECDICT"),
        ],
    )
    conn.commit()
    conn.execute("ANALYZE;")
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

    digest = sha.hexdigest()
    raw_mb = os.path.getsize(out_path) / (1024 * 1024)
    gz_mb = os.path.getsize(gz_path) / (1024 * 1024)
    print(
        f"BUILT {out_path} entries={len(seen_entries)} forms={len(form_batch)} "
        f"raw={raw_mb:.2f}MB gz={gz_mb:.2f}MB sha256={digest} elapsed={time.perf_counter()-t0:.2f}s"
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--csv", required=True, help="Path to raw ECDICT ecdict.csv")
    parser.add_argument("--out", default="ecdict-80k.db", help="Output SQLite DB path")
    parser.add_argument("--limit", type=int, default=80000, help="Trimmed entry count")
    args = parser.parse_args()
    build_db(args.csv, args.out, args.limit)


if __name__ == "__main__":
    main()
