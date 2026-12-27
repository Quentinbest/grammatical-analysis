import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { TokenNote, TokenNoteRole } from "../../domain/cardViewModel.ts";
import { UI_COPY } from "../../domain/copy.ts";
import type { TokenId } from "../../domain/types.ts";

export interface PopoverPosition {
  readonly left: number;
  readonly top: number;
  readonly placement: "above" | "below";
}

export interface ConstituentPopoverProps {
  readonly wrapRef: RefObject<HTMLDivElement | null>;
  readonly activeId: TokenId;
  readonly popoverId: string;
  readonly activeNote: TokenNote;
  readonly isLocked: boolean;
  readonly layoutVersion: string;
  readonly onDismiss: (restoreFocus: boolean) => void;
}

function roleDotColorVar(role: TokenNoteRole): string {
  switch (role) {
    case "subj":
      return "var(--subj-fg)";
    case "pred":
      return "var(--pred-fg)";
    case "obj":
      return "var(--obj-fg)";
    case "comp":
      return "var(--comp-fg)";
    case "mod":
      return "var(--mod-fg)";
    case "conn":
      return "var(--conn-fg)";
    case "gap":
      return "var(--gap-fg)";
    default: {
      const _exhaustive: never = role;
      return _exhaustive;
    }
  }
}

export function ConstituentPopover({
  wrapRef,
  activeId,
  popoverId,
  activeNote,
  isLocked,
  layoutVersion,
  onDismiss,
}: ConstituentPopoverProps) {
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const [popoverPos, setPopoverPos] = useState<PopoverPosition | null>(null);

  const recomputePopoverPosition = useCallback(() => {
    const wrap = wrapRef.current;
    const pop = popoverRef.current;
    if (!wrap || !pop) {
      setPopoverPos((prev) => (prev === null ? prev : null));
      return;
    }

    const activeEl = Array.from(wrap.querySelectorAll<HTMLElement>("[data-tok-id]")).find(
      (el) => el.dataset.tokId === activeId,
    );
    if (!activeEl) {
      setPopoverPos((prev) => (prev === null ? prev : null));
      return;
    }

    const wrapRect = wrap.getBoundingClientRect();
    const elRect = activeEl.getBoundingClientRect();
    const popW = pop.offsetWidth || 280;
    const popH = pop.offsetHeight || 86;
    const hasMicroSub = activeEl.querySelector(".micro-sub") !== null;
    const centerX = elRect.left - wrapRect.left + elRect.width / 2;
    const maxLeft = Math.max(0, wrapRect.width - popW);
    const rawLeft = Math.max(0, Math.min(maxLeft, centerX - popW / 2));

    const topAbove = elRect.top - wrapRect.top - popH - 10;
    const topBelow = elRect.bottom - wrapRect.top + (hasMicroSub ? 20 : 10);
    const topbar = document.querySelector<HTMLElement>(".app-topbar");
    const topbarBottom = topbar ? topbar.getBoundingClientRect().bottom : 0;
    const viewportPopTop = elRect.top - popH - 10;
    const clearsTopbar = topbarBottom > 0 ? viewportPopTop >= topbarBottom + 4 : true;
    const useAbove = topAbove >= -8 && clearsTopbar;
    const rawTop = useAbove ? topAbove : topBelow;

    const left = Number.isFinite(rawLeft) ? Math.round(rawLeft) : 0;
    const top = Number.isFinite(rawTop) ? Math.round(rawTop) : 0;
    const placement = useAbove ? "above" : "below";

    setPopoverPos((prev) =>
      prev && prev.left === left && prev.top === top && prev.placement === placement
        ? prev
        : { left, top, placement },
    );
  }, [wrapRef, activeId]);

  useLayoutEffect(() => {
    recomputePopoverPosition();
  }, [recomputePopoverPosition, layoutVersion, isLocked]);

  useEffect(() => {
    const wrap = wrapRef.current;
    const pop = popoverRef.current;
    if (!wrap || typeof ResizeObserver === "undefined") {
      return undefined;
    }
    const observer = new ResizeObserver(() => {
      recomputePopoverPosition();
    });
    observer.observe(wrap);
    if (pop) {
      observer.observe(pop);
    }
    return () => {
      observer.disconnect();
    };
  }, [wrapRef, recomputePopoverPosition, isLocked]);

  useEffect(() => {
    const onScroll = () => {
      recomputePopoverPosition();
    };
    window.addEventListener("scroll", onScroll, { passive: true, capture: true });
    return () => {
      window.removeEventListener("scroll", onScroll, { capture: true });
    };
  }, [recomputePopoverPosition]);

  useEffect(() => {
    if (!isLocked) {
      return undefined;
    }
    const onDocumentClick = (event: MouseEvent) => {
      if (!(event.target instanceof Element)) {
        return;
      }
      if (
        event.target.closest('[data-tok-id][data-has-note="true"]') ||
        event.target.closest(".constituent-popover") ||
        event.target.closest(".ctrl-btn") ||
        event.target.closest("[data-fold-clause]")
      ) {
        return;
      }
      onDismiss(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (document.querySelector('[role="dialog"][aria-modal="true"]')) {
          return;
        }
        onDismiss(true);
      }
    };
    document.addEventListener("click", onDocumentClick);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("click", onDocumentClick);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [isLocked, onDismiss]);

  return (
    <div
      ref={popoverRef}
      id={popoverId}
      className={`constituent-popover${isLocked ? " is-locked" : ""}`}
      role={isLocked ? "dialog" : "tooltip"}
      aria-label={UI_COPY.a11y.constituentNote(activeNote.title)}
      data-constituent-popover="true"
      data-locked={isLocked ? "true" : "false"}
      data-placement={popoverPos?.placement ?? "below"}
      style={
        popoverPos
          ? { left: `${popoverPos.left}px`, top: `${popoverPos.top}px` }
          : { left: "0px", top: "0px" }
      }
    >
      <div className="popover-head">
        <span className="popover-title">
          <span
            className="popover-role-dot"
            style={{ backgroundColor: roleDotColorVar(activeNote.role) }}
            aria-hidden="true"
          />
          <span>成分说明 · {activeNote.title}</span>
        </span>
        <span className="popover-meta">
          <span className="popover-pill">{isLocked ? "已锁定" : "悬停预览"}</span>
          {isLocked ? (
            <button
              type="button"
              className="popover-close"
              aria-label={UI_COPY.a11y.closeConstituentNote}
              onClick={(event) => {
                event.stopPropagation();
                onDismiss(true);
              }}
            >
              ×
            </button>
          ) : null}
        </span>
      </div>
      <div className="popover-body">{activeNote.note}</div>
    </div>
  );
}
