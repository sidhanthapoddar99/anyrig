import { useEffect, useState } from "react";
import { getVersion, ServiceError } from "@/lib/api";

type Version =
  | { state: "loading" }
  | { state: "ready"; version: string }
  | { state: "failed"; message: string; fix: string };

export function useVersion(): Version {
  const [version, setVersion] = useState<Version>({ state: "loading" });
  useEffect(() => {
    const abort = new AbortController();
    getVersion(abort.signal).then(
      (result) => setVersion({ state: "ready", version: result.version }),
      (error: unknown) => {
        if (abort.signal.aborted) return;
        const known = error instanceof ServiceError;
        setVersion({
          state: "failed",
          message: known ? error.message : "Something went wrong on this page.",
          fix: known ? error.fix : "Reload the page.",
        });
      },
    );
    return () => abort.abort();
  }, []);
  return version;
}
