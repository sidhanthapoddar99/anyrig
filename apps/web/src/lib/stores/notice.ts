// The one small notice at the bottom, such as "Saved in config.toml".
import { useSyncExternalStore } from "react";

const SHOWN_FOR = 4000;

export interface Notice {
  id: number;
  text: string;
}

let notice: Notice | null = null;
let last = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
const listeners = new Set<() => void>();

function set(next: Notice | null) {
  notice = next;
  for (const listener of listeners) listener();
}

export function say(text: string) {
  clearTimeout(timer);
  last += 1;
  set({ id: last, text });
  timer = setTimeout(() => set(null), SHOWN_FOR);
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

export const useNotice = () => useSyncExternalStore(subscribe, () => notice, () => null);
