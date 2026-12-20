import type { KeyboardEvent, MouseEvent } from "react";
import { handleActivatableKeyDown } from "../../domain/rovingFocus.ts";
import type { TokenId } from "../../domain/types.ts";

export interface ConstituentInteractionHandlers {
  readonly onHover: (id: TokenId) => void;
  readonly onLeave: (id: TokenId) => void;
  readonly onActivate: (id: TokenId) => void;
}

export interface InteractiveConstituentProps {
  readonly "data-tok-id": TokenId;
  readonly "data-has-note"?: "true";
  readonly role?: "button";
  readonly tabIndex?: 0;
  readonly onMouseEnter?: () => void;
  readonly onMouseLeave?: () => void;
  readonly onClick?: (event: MouseEvent<HTMLSpanElement>) => void;
  readonly onKeyDown?: (event: KeyboardEvent<HTMLSpanElement>) => void;
}

export function buildConstituentInteractionProps(
  id: TokenId,
  hasNote: boolean,
  handlers: ConstituentInteractionHandlers,
): InteractiveConstituentProps {
  if (!hasNote) {
    return { "data-tok-id": id };
  }
  return {
    "data-tok-id": id,
    "data-has-note": "true",
    role: "button",
    tabIndex: 0,
    onMouseEnter: () => handlers.onHover(id),
    onMouseLeave: () => handlers.onLeave(id),
    onClick: (event) => {
      event.stopPropagation();
      handlers.onActivate(id);
    },
    onKeyDown: (event) => {
      handleActivatableKeyDown(event, () => handlers.onActivate(id));
    },
  };
}
