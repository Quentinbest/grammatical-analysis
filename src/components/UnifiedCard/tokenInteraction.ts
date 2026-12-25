import type { KeyboardEvent, MouseEvent } from "react";
import { handleActivatableKeyDown } from "../../domain/rovingFocus.ts";
import type { TokenId } from "../../domain/types.ts";

export interface ConstituentInteractionHandlers {
  readonly onHover: (id: TokenId) => void;
  readonly onLeave: (id: TokenId) => void;
  readonly onActivate: (id: TokenId, triggerEl: HTMLElement) => void;
}

export interface ConstituentAriaState {
  readonly lockedId: TokenId | null;
  readonly activeId: TokenId | null;
  readonly popoverId: string | undefined;
}

export interface InteractiveConstituentProps {
  readonly "data-tok-id": TokenId;
  readonly "data-has-note"?: "true";
  readonly role?: "button";
  readonly tabIndex?: 0;
  readonly "aria-expanded"?: boolean;
  readonly "aria-describedby"?: string;
  readonly onMouseEnter?: () => void;
  readonly onMouseLeave?: () => void;
  readonly onClick?: (event: MouseEvent<HTMLSpanElement>) => void;
  readonly onKeyDown?: (event: KeyboardEvent<HTMLSpanElement>) => void;
}

export function buildConstituentInteractionProps(
  id: TokenId,
  hasNote: boolean,
  handlers: ConstituentInteractionHandlers,
  aria?: ConstituentAriaState,
): InteractiveConstituentProps {
  if (!hasNote) {
    return { "data-tok-id": id };
  }
  const isLocked = aria?.lockedId === id;
  const isActive = aria?.activeId === id;
  return {
    "data-tok-id": id,
    "data-has-note": "true",
    role: "button",
    tabIndex: 0,
    "aria-expanded": isLocked,
    "aria-describedby": isActive && aria?.popoverId ? aria.popoverId : undefined,
    onMouseEnter: () => handlers.onHover(id),
    onMouseLeave: () => handlers.onLeave(id),
    onClick: (event) => {
      event.stopPropagation();
      handlers.onActivate(id, event.currentTarget);
    },
    onKeyDown: (event) => {
      const triggerEl = event.currentTarget;
      handleActivatableKeyDown(event, () => handlers.onActivate(id, triggerEl));
    },
  };
}
