// The answer that costs money or ends something has to be a decision of its own. The second click of a double
// click and a key that is held down are none.
import { type KeyboardEvent, type MouseEvent, useLayoutEffect, useRef } from "react";

/** As long as the slowest double click of the usual systems. */
export const TOO_SOON = 500;

/** Whether a question that is there since then was answered before anybody could read it. */
export const isRash = (since: number, now: number) => now - since < TOO_SOON;

/** Lets a click through only when the question has stood there long enough to be read. */
export function useCalmYes(open: boolean) {
  const since = useRef(Number.POSITIVE_INFINITY);
  useLayoutEffect(() => {
    since.current = open ? performance.now() : Number.POSITIVE_INFINITY;
  }, [open]);
  return (yes: () => void) => (event: MouseEvent) => {
    if (isRash(since.current, performance.now())) event.preventDefault();
    else yes();
  };
}

/** Swallows what a held Enter or a held space key repeats. */
export function calmPress(event: KeyboardEvent) {
  if (event.repeat && (event.key === "Enter" || (event.key === " " && !(event.target instanceof HTMLInputElement)))) {
    event.preventDefault();
    event.stopPropagation();
  }
}
