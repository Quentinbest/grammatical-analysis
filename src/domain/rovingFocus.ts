export type RovingKey = "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" | "Home" | "End";

export function nextRovingIndex(
  current: number,
  count: number,
  key: string,
  orientation: "horizontal" | "vertical",
): number | null {
  if (count <= 0) {
    return null;
  }

  const prevKey = orientation === "horizontal" ? "ArrowLeft" : "ArrowUp";
  const nextKey = orientation === "horizontal" ? "ArrowRight" : "ArrowDown";
  const outOfRange = current < 0 || current >= count;

  if (key === "Home") {
    return 0;
  }
  if (key === "End") {
    return count - 1;
  }
  if (key === nextKey) {
    return outOfRange ? 0 : (current + 1) % count;
  }
  if (key === prevKey) {
    return outOfRange ? count - 1 : (current - 1 + count) % count;
  }
  return null;
}

export function handleActivatableKeyDown(
  event: { key: string; preventDefault: () => void; stopPropagation: () => void },
  onActivate: () => void,
): void {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    event.stopPropagation();
    onActivate();
  }
}

export function handleRovingKeyDown(
  container: ParentNode | null,
  event: { readonly key: string; preventDefault: () => void },
  selector: string,
  orientation: "horizontal" | "vertical",
  activate = false,
): boolean {
  if (!container) {
    return false;
  }
  const items = Array.from(container.querySelectorAll<HTMLElement>(selector));
  const current =
    document.activeElement instanceof HTMLElement ? items.indexOf(document.activeElement) : -1;
  const next = nextRovingIndex(current, items.length, event.key, orientation);
  if (next === null) {
    return false;
  }
  const target = items[next];
  if (!target) {
    return false;
  }
  event.preventDefault();
  target.focus();
  if (activate) {
    target.click();
  }
  return true;
}
