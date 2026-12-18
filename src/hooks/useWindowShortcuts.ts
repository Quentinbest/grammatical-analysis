import { useEffect, useRef } from "react";

export interface WindowShortcutHandlers {
  readonly onOpenSettings: () => void;
  readonly onSelectGrammarMode: () => void;
  readonly onSelectWordMode: () => void;
  readonly onFocusInput: () => void;
}

export function useWindowShortcuts(handlers: WindowShortcutHandlers): void {
  const handlersRef = useRef(handlers);
  handlersRef.current = handlers;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.defaultPrevented) {
        return;
      }
      if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey) {
        return;
      }
      switch (event.key) {
        case "1":
          event.preventDefault();
          handlersRef.current.onSelectGrammarMode();
          break;
        case "2":
          event.preventDefault();
          handlersRef.current.onSelectWordMode();
          break;
        case "k":
        case "K":
          event.preventDefault();
          handlersRef.current.onFocusInput();
          break;
        case ",":
          event.preventDefault();
          handlersRef.current.onOpenSettings();
          break;
        default:
          break;
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
