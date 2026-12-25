import { useEffect, useState } from "react";

/** The value once it has stayed the same for a moment, so a question goes out after the typing and not with each key. */
export function useSettled<T>(value: T, after = 300): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), after);
    return () => clearTimeout(timer);
  }, [value, after]);
  return settled;
}
