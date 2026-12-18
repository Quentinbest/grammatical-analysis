// @vitest-environment jsdom
import { act, createElement } from "react";
import { type Root, createRoot } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type WindowShortcutHandlers, useWindowShortcuts } from "../useWindowShortcuts.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function createHandlers(): WindowShortcutHandlers {
  return {
    onOpenSettings: vi.fn(),
    onSelectGrammarMode: vi.fn(),
    onSelectWordMode: vi.fn(),
    onFocusInput: vi.fn(),
  };
}

function mountHook(initialHandlers: WindowShortcutHandlers) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const root: Root = createRoot(container);

  function Harness({ handlers }: { handlers: WindowShortcutHandlers }) {
    useWindowShortcuts(handlers);
    return null;
  }

  act(() => {
    root.render(createElement(Harness, { handlers: initialHandlers }));
  });

  return {
    container,
    rerender(nextHandlers: WindowShortcutHandlers) {
      act(() => {
        root.render(createElement(Harness, { handlers: nextHandlers }));
      });
    },
    unmount() {
      act(() => {
        root.unmount();
      });
      container.remove();
    },
  };
}

function dispatchKey(init: KeyboardEventInit, target: EventTarget = window): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

describe("useWindowShortcuts", () => {
  let cleanup: (() => void) | null = null;

  afterEach(() => {
    cleanup?.();
    cleanup = null;
  });

  it.each([
    ["metaKey", { metaKey: true }],
    ["ctrlKey", { ctrlKey: true }],
  ] as const)("handles all four chords with %s", (_label, modifier) => {
    const handlers = createHandlers();
    const mounted = mountHook(handlers);
    cleanup = mounted.unmount;

    expect(dispatchKey({ key: "1", ...modifier }).defaultPrevented).toBe(true);
    expect(handlers.onSelectGrammarMode).toHaveBeenCalledTimes(1);

    expect(dispatchKey({ key: "2", ...modifier }).defaultPrevented).toBe(true);
    expect(handlers.onSelectWordMode).toHaveBeenCalledTimes(1);

    expect(dispatchKey({ key: "k", ...modifier }).defaultPrevented).toBe(true);
    expect(dispatchKey({ key: "K", ...modifier }).defaultPrevented).toBe(true);
    expect(handlers.onFocusInput).toHaveBeenCalledTimes(2);

    expect(dispatchKey({ key: ",", ...modifier }).defaultPrevented).toBe(true);
    expect(handlers.onOpenSettings).toHaveBeenCalledTimes(1);
  });

  it("suppresses shortcuts while IME composition is active", () => {
    const handlers = createHandlers();
    const mounted = mountHook(handlers);
    cleanup = mounted.unmount;

    const event = dispatchKey({ key: "k", metaKey: true, isComposing: true });
    expect(event.defaultPrevented).toBe(false);
    expect(handlers.onFocusInput).not.toHaveBeenCalled();
  });

  it("ignores plain keys and Escape, including inside editable elements", () => {
    const handlers = createHandlers();
    const mounted = mountHook(handlers);
    cleanup = mounted.unmount;

    const input = document.createElement("input");
    mounted.container.appendChild(input);

    for (const key of ["1", "2", "k", "K", ",", "Escape"]) {
      expect(dispatchKey({ key }, input).defaultPrevented).toBe(false);
    }
    expect(handlers.onSelectGrammarMode).not.toHaveBeenCalled();
    expect(handlers.onSelectWordMode).not.toHaveBeenCalled();
    expect(handlers.onFocusInput).not.toHaveBeenCalled();
    expect(handlers.onOpenSettings).not.toHaveBeenCalled();
  });

  it("ignores chords that also hold altKey or shiftKey", () => {
    const handlers = createHandlers();
    const mounted = mountHook(handlers);
    cleanup = mounted.unmount;

    expect(dispatchKey({ key: "1", metaKey: true, altKey: true }).defaultPrevented).toBe(false);
    expect(dispatchKey({ key: "2", metaKey: true, shiftKey: true }).defaultPrevented).toBe(false);
    expect(dispatchKey({ key: "k", ctrlKey: true, altKey: true }).defaultPrevented).toBe(false);
    expect(dispatchKey({ key: ",", ctrlKey: true, shiftKey: true }).defaultPrevented).toBe(false);

    expect(handlers.onSelectGrammarMode).not.toHaveBeenCalled();
    expect(handlers.onSelectWordMode).not.toHaveBeenCalled();
    expect(handlers.onFocusInput).not.toHaveBeenCalled();
    expect(handlers.onOpenSettings).not.toHaveBeenCalled();
  });

  it("runs in bubble phase and skips events already prevented by a child", () => {
    const handlers = createHandlers();
    const mounted = mountHook(handlers);
    cleanup = mounted.unmount;

    const child = document.createElement("button");
    child.addEventListener("keydown", (event) => event.preventDefault());
    mounted.container.appendChild(child);

    dispatchKey({ key: "k", metaKey: true }, child);
    expect(handlers.onFocusInput).not.toHaveBeenCalled();
  });

  it("uses the latest handlers after rerender and cleans up on unmount", () => {
    const first = createHandlers();
    const second = createHandlers();
    const mounted = mountHook(first);

    mounted.rerender(second);
    dispatchKey({ key: ",", metaKey: true });
    expect(first.onOpenSettings).not.toHaveBeenCalled();
    expect(second.onOpenSettings).toHaveBeenCalledTimes(1);

    mounted.unmount();
    dispatchKey({ key: ",", metaKey: true });
    expect(second.onOpenSettings).toHaveBeenCalledTimes(1);
  });
});
