import { useEffect } from "react";

/** Puts the page's name on the browser's tab. */
export function useTitle(title: string) {
  useEffect(() => {
    document.title = title === "anyrig" ? title : `${title} · anyrig`;
  }, [title]);
}
