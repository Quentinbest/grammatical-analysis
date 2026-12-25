import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { UI_COPY } from "../../domain/copy.ts";
import { handleRovingKeyDown } from "../../domain/rovingFocus.ts";
import { CARD_THEMES, type CardTheme, getThemeDefinition } from "../../domain/themes.ts";

export interface ThemePickerProps {
  readonly theme: CardTheme;
  readonly onSelectTheme: (theme: CardTheme) => void;
}

export function ThemePicker({ theme, onSelectTheme }: ThemePickerProps) {
  const [open, setOpen] = useState(false);
  const [align, setAlign] = useState<"right" | "left">("right");
  const rootRef = useRef<HTMLDivElement | null>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const activeDef = getThemeDefinition(theme);

  useLayoutEffect(() => {
    if (!open) {
      return undefined;
    }
    const updateAlign = () => {
      const root = rootRef.current;
      const pop = popoverRef.current;
      if (!root || !pop) {
        return;
      }
      const rootRect = root.getBoundingClientRect();
      const popWidth = pop.offsetWidth || 168;
      const nextAlign = rootRect.right - popWidth < 8 ? "left" : "right";
      setAlign((prev) => (prev === nextAlign ? prev : nextAlign));
    };
    updateAlign();
    window.addEventListener("resize", updateAlign);
    return () => {
      window.removeEventListener("resize", updateAlign);
    };
  }, [open]);

  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const onOutsideEvent = (event: Event) => {
      const root = rootRef.current;
      if (root && event.target instanceof Node && !root.contains(event.target)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setOpen(false);
        return;
      }
      const root = rootRef.current;
      const active = document.activeElement;
      if (!root || !(active instanceof Node) || !root.contains(active)) {
        return;
      }
      handleRovingKeyDown(root, event, '[role="option"]:not(:disabled)', "vertical");
    };
    document.addEventListener("mousedown", onOutsideEvent);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      document.removeEventListener("mousedown", onOutsideEvent);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  return (
    <div ref={rootRef} className="theme-picker">
      <button
        type="button"
        className="theme-picker-trigger"
        aria-label={UI_COPY.a11y.themeSelect}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span
          className="theme-swatch-dot"
          style={{ backgroundColor: activeDef.swatch }}
          aria-hidden="true"
        />
        <span className="theme-picker-label">{activeDef.label}</span>
        <svg
          className={`theme-picker-chevron${open ? " open" : ""}`}
          width="12"
          height="12"
          viewBox="0 0 12 12"
          fill="none"
          aria-hidden="true"
        >
          <path
            d="M3 4.5 6 7.5 9 4.5"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>

      {open ? (
        <div
          ref={popoverRef}
          className="theme-picker-popover"
          role="listbox"
          aria-label={UI_COPY.a11y.themeOptions}
          data-align={align}
        >
          {CARD_THEMES.map((def) => {
            const selected = def.id === theme;
            return (
              <button
                key={def.id}
                type="button"
                role="option"
                aria-selected={selected}
                className={`theme-picker-option${selected ? " selected" : ""}`}
                data-theme-id={def.id}
                onClick={() => {
                  onSelectTheme(def.id);
                  setOpen(false);
                }}
              >
                <span
                  className="theme-swatch-dot"
                  style={{ backgroundColor: def.swatch }}
                  aria-hidden="true"
                />
                <span className="theme-picker-opt-label">{def.label}</span>
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
