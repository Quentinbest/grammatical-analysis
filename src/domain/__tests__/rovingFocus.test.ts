// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  handleActivatableKeyDown,
  handleRovingKeyDown,
  nextRovingIndex,
} from "../rovingFocus.ts";

describe("nextRovingIndex", () => {
  it("returns null for empty lists", () => {
    expect(nextRovingIndex(0, 0, "ArrowDown", "vertical")).toBeNull();
    expect(nextRovingIndex(0, -1, "ArrowRight", "horizontal")).toBeNull();
    expect(nextRovingIndex(0, 0, "Home", "horizontal")).toBeNull();
  });

  it("wraps around in horizontal orientation", () => {
    expect(nextRovingIndex(0, 3, "ArrowRight", "horizontal")).toBe(1);
    expect(nextRovingIndex(2, 3, "ArrowRight", "horizontal")).toBe(0);
    expect(nextRovingIndex(0, 3, "ArrowLeft", "horizontal")).toBe(2);
    expect(nextRovingIndex(1, 3, "ArrowLeft", "horizontal")).toBe(0);
    expect(nextRovingIndex(1, 3, "Home", "horizontal")).toBe(0);
    expect(nextRovingIndex(1, 3, "End", "horizontal")).toBe(2);
  });

  it("wraps around in vertical orientation", () => {
    expect(nextRovingIndex(0, 3, "ArrowDown", "vertical")).toBe(1);
    expect(nextRovingIndex(2, 3, "ArrowDown", "vertical")).toBe(0);
    expect(nextRovingIndex(0, 3, "ArrowUp", "vertical")).toBe(2);
    expect(nextRovingIndex(1, 3, "ArrowUp", "vertical")).toBe(0);
    expect(nextRovingIndex(2, 3, "Home", "vertical")).toBe(0);
    expect(nextRovingIndex(0, 3, "End", "vertical")).toBe(2);
  });

  it("enters from start or end when current index is out of range", () => {
    expect(nextRovingIndex(-1, 3, "ArrowDown", "vertical")).toBe(0);
    expect(nextRovingIndex(-1, 3, "ArrowUp", "vertical")).toBe(2);
    expect(nextRovingIndex(5, 3, "ArrowRight", "horizontal")).toBe(0);
    expect(nextRovingIndex(5, 3, "ArrowLeft", "horizontal")).toBe(2);
  });

  it("ignores keys that do not match the orientation", () => {
    expect(nextRovingIndex(0, 3, "ArrowDown", "horizontal")).toBeNull();
    expect(nextRovingIndex(0, 3, "ArrowUp", "horizontal")).toBeNull();
    expect(nextRovingIndex(0, 3, "ArrowLeft", "vertical")).toBeNull();
    expect(nextRovingIndex(0, 3, "ArrowRight", "vertical")).toBeNull();
    expect(nextRovingIndex(0, 3, "Enter", "vertical")).toBeNull();
    expect(nextRovingIndex(0, 3, "Escape", "horizontal")).toBeNull();
  });
});

describe("handleActivatableKeyDown", () => {
  it("activates on Enter and Space and stops default/propagation", () => {
    for (const key of ["Enter", " "]) {
      const preventDefault = vi.fn();
      const stopPropagation = vi.fn();
      const onActivate = vi.fn();
      handleActivatableKeyDown({ key, preventDefault, stopPropagation }, onActivate);
      expect(preventDefault).toHaveBeenCalledTimes(1);
      expect(stopPropagation).toHaveBeenCalledTimes(1);
      expect(onActivate).toHaveBeenCalledTimes(1);
    }
  });

  it("ignores other keys", () => {
    const preventDefault = vi.fn();
    const stopPropagation = vi.fn();
    const onActivate = vi.fn();
    handleActivatableKeyDown({ key: "Escape", preventDefault, stopPropagation }, onActivate);
    expect(preventDefault).not.toHaveBeenCalled();
    expect(stopPropagation).not.toHaveBeenCalled();
    expect(onActivate).not.toHaveBeenCalled();
  });
});

describe("handleRovingKeyDown", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  it("moves focus without clicking when activate is false", () => {
    const root = document.createElement("div");
    const a = document.createElement("button");
    const b = document.createElement("button");
    a.setAttribute("role", "option");
    b.setAttribute("role", "option");
    const onClickB = vi.fn();
    b.addEventListener("click", onClickB);
    root.append(a, b);
    document.body.append(root);
    a.focus();

    const preventDefault = vi.fn();
    const handled = handleRovingKeyDown(root, { key: "ArrowDown", preventDefault }, '[role="option"]', "vertical");
    expect(handled).toBe(true);
    expect(preventDefault).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(b);
    expect(onClickB).not.toHaveBeenCalled();
  });

  it("moves focus and clicks target when activate is true", () => {
    const root = document.createElement("div");
    const a = document.createElement("button");
    const b = document.createElement("button");
    a.setAttribute("role", "tab");
    b.setAttribute("role", "tab");
    const onClickB = vi.fn();
    b.addEventListener("click", onClickB);
    root.append(a, b);
    document.body.append(root);
    a.focus();

    const preventDefault = vi.fn();
    const handled = handleRovingKeyDown(root, { key: "ArrowRight", preventDefault }, '[role="tab"]', "horizontal", true);
    expect(handled).toBe(true);
    expect(document.activeElement).toBe(b);
    expect(onClickB).toHaveBeenCalledTimes(1);
  });
});
