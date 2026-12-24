import { Logo } from "@/components/logo";
import { useVersion } from "./functions/use-version";

/** The first page: the name and the version of the program that serves it. */
export function Home() {
  const version = useVersion();
  return (
    <>
      <Logo />
      <h1 className="text-xl text-fg-1">anyrig</h1>
      <div className="min-h-10 text-sm text-fg-2" aria-live="polite">
        {version.state === "ready" && <p>Version {version.version}</p>}
        {version.state === "failed" && (
          <>
            <p>{version.message}</p>
            <p>{version.fix}</p>
          </>
        )}
      </div>
    </>
  );
}
