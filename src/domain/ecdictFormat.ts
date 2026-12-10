export interface EcdictPosGroup {
  readonly pos: string;
  readonly zhSenses: readonly string[];
  readonly enDefs: readonly string[];
}

export interface EcdictInflection {
  readonly code: string;
  readonly label: string;
  readonly value: string;
}

const POS_LINE_RE = /^([a-z]{1,5}\.|\[[^\]]+\])\s*(.+)$/i;

const EXCHANGE_LABELS: Readonly<Record<string, string>> = {
  p: "过去式",
  d: "过去分词",
  i: "现在分词",
  "3": "三单",
  r: "比较级",
  t: "最高级",
  s: "复数",
};

const EXCHANGE_ORDER = ["s", "p", "d", "i", "3", "r", "t"] as const;

function normalizePosKey(rawPos: string): string {
  const lower = rawPos.trim().toLowerCase();
  if (lower === "vt." || lower === "vi.") {
    return lower;
  }
  if (lower === "a.") {
    return "adj.";
  }
  if (lower === "r.") {
    return "adv.";
  }
  return lower;
}

function broadPosBucket(pos: string): string {
  if (pos === "vt." || pos === "vi." || pos === "v.") {
    return "v.";
  }
  if (pos === "a." || pos === "adj." || pos === "s.") {
    return "adj.";
  }
  if (pos === "r." || pos === "adv.") {
    return "adv.";
  }
  return pos;
}

function splitLines(raw: string): string[] {
  return raw
    .split(/\\n|\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

export function parseEcdictPosGroups(
  translation: string,
  definition: string,
): readonly EcdictPosGroup[] {
  const groups: Array<{ pos: string; zhSenses: string[]; enDefs: string[] }> = [];
  const byPos = new Map<string, { pos: string; zhSenses: string[]; enDefs: string[] }>();

  const ensureGroup = (pos: string) => {
    const existing = byPos.get(pos);
    if (existing) {
      return existing;
    }
    const created = { pos, zhSenses: [], enDefs: [] };
    byPos.set(pos, created);
    groups.push(created);
    return created;
  };

  for (const line of splitLines(translation)) {
    const match = POS_LINE_RE.exec(line);
    if (match?.[1] && match[2]) {
      const pos = normalizePosKey(match[1]);
      const sense = match[2].trim();
      if (sense) {
        ensureGroup(pos).zhSenses.push(sense);
      }
    } else {
      ensureGroup("").zhSenses.push(line);
    }
  }

  for (const line of splitLines(definition)) {
    const match = POS_LINE_RE.exec(line);
    const rawPos = match?.[1] ? normalizePosKey(match[1]) : "";
    const defText = match?.[2] ? match[2].trim() : line;
    if (!defText) {
      continue;
    }
    const bucket = broadPosBucket(rawPos);
    const exactTarget = byPos.get(rawPos);
    const bucketTarget =
      exactTarget ??
      groups.find((g) => g.pos !== "" && broadPosBucket(g.pos) === bucket);
    const target = bucketTarget ?? ensureGroup(rawPos);
    if (target.enDefs.length < 3) {
      target.enDefs.push(defText);
    }
  }

  return groups;
}

export function parseEcdictExchange(exchange: string): readonly EcdictInflection[] {
  if (!exchange.trim()) {
    return [];
  }
  const seen = new Map<string, string>();
  for (const part of exchange.split("/")) {
    const colon = part.indexOf(":");
    if (colon <= 0) {
      continue;
    }
    const code = part.slice(0, colon).trim();
    const val = part.slice(colon + 1).trim();
    if (!val || !(code in EXCHANGE_LABELS)) {
      continue;
    }
    if (!seen.has(code)) {
      seen.set(code, val);
    }
  }

  const out: EcdictInflection[] = [];
  for (const code of EXCHANGE_ORDER) {
    const value = seen.get(code);
    const label = EXCHANGE_LABELS[code];
    if (value && label) {
      out.push({
        code,
        label,
        value,
      });
    }
  }
  return out;
}

export function formatRelativeLookupAge(timestampMs: number, nowMs = Date.now()): string {
  if (timestampMs <= 0) {
    return "";
  }
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 60) {
    return "刚刚";
  }
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) {
    return `${diffMin} 分钟前`;
  }
  const diffHour = Math.floor(diffMin / 60);
  if (diffHour < 24) {
    return `${diffHour} 小时前`;
  }
  const diffDay = Math.floor(diffHour / 24);
  if (diffDay < 30) {
    return `${diffDay} 天前`;
  }
  const diffMonth = Math.floor(diffDay / 30);
  return `${diffMonth} 个月前`;
}
