import { describe, expect, it } from "vitest";
import {
  formatRelativeLookupAge,
  parseEcdictExchange,
  parseEcdictPosGroups,
} from "../ecdictFormat.ts";

describe("ecdictFormat", () => {
  it("groups Chinese translations and WordNet English definitions by POS", () => {
    const groups = parseEcdictPosGroups(
      "n. 核准, 制裁, 处罚\\nvt. 制定制裁规则, 认可, 核准",
      "n. formal and explicit approval\\nn. a mechanism of social control\\nv. give authority or permission to",
    );
    expect(groups).toHaveLength(2);
    expect(groups[0]?.pos).toBe("n.");
    expect(groups[0]?.zhSenses).toEqual(["核准, 制裁, 处罚"]);
    expect(groups[0]?.enDefs).toEqual([
      "formal and explicit approval",
      "a mechanism of social control",
    ]);
    expect(groups[1]?.pos).toBe("vt.");
    expect(groups[1]?.enDefs).toEqual(["give authority or permission to"]);
  });

  it("parses morphology inflections in stable order and skips lemma metadata codes 0 and 1", () => {
    const forms = parseEcdictExchange("p:ran/i:running/d:run/0:run/1:d/3:runs/s:runs");
    expect(forms.map((f) => `${f.code}:${f.value}`)).toEqual([
      "s:runs",
      "p:ran",
      "d:run",
      "i:running",
      "3:runs",
    ]);
  });

  it("formats relative lookup age cleanly", () => {
    const now = 1_700_000_000_000;
    expect(formatRelativeLookupAge(now - 20_000, now)).toBe("刚刚");
    expect(formatRelativeLookupAge(now - 5 * 60_000, now)).toBe("5 分钟前");
    expect(formatRelativeLookupAge(now - 3 * 3_600_000, now)).toBe("3 小时前");
    expect(formatRelativeLookupAge(now - 2 * 86_400_000, now)).toBe("2 天前");
  });
});
