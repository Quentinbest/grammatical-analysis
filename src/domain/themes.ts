export const CARD_THEMES = [
  {
    id: "oxford-navy",
    label: "Oxford Navy",
    nativeTheme: "dark",
    windowBackground: "#10192a",
    swatch: "#141f33",
  },
  {
    id: "warm-paper",
    label: "Warm Paper",
    nativeTheme: "light",
    windowBackground: "#f3eee5",
    swatch: "#efe6d5",
  },
  {
    id: "sage-study",
    label: "Sage Study",
    nativeTheme: "light",
    windowBackground: "#ebf2ed",
    swatch: "#c9dfd1",
  },
  {
    id: "editorial-slate",
    label: "Editorial Slate",
    nativeTheme: "light",
    windowBackground: "#f3f6f9",
    swatch: "#dce5f0",
  },
] as const;

export type CardThemeDefinition = (typeof CARD_THEMES)[number];
export type CardTheme = CardThemeDefinition["id"];

export const DEFAULT_THEME: CardTheme = "oxford-navy";

export function isCardTheme(value: unknown): value is CardTheme {
  return typeof value === "string" && CARD_THEMES.some((entry) => entry.id === value);
}

const THEME_BY_ID: Readonly<Record<CardTheme, CardThemeDefinition>> = {
  "oxford-navy": CARD_THEMES[0],
  "warm-paper": CARD_THEMES[1],
  "sage-study": CARD_THEMES[2],
  "editorial-slate": CARD_THEMES[3],
};

export function getThemeDefinition(theme: CardTheme): CardThemeDefinition {
  return THEME_BY_ID[theme];
}
