import { RadioGroup } from "radix-ui";
import { cn } from "@/lib/utils";
import { chooseTheme, type Theme, useTheme } from "@/lib/stores/theme";

const CHOICES: { theme: Theme; label: string }[] = [
  { theme: "system", label: "System" },
  { theme: "light", label: "Light" },
  { theme: "dark", label: "Dark" },
];

/** A small drawing of the page in one theme. */
const Picture = ({ theme, className }: { theme: "light" | "dark"; className?: string }) => (
  <span data-theme={theme} className={cn("absolute inset-0 flex gap-1.5 bg-bg-1 p-2", className)}>
    <span className="flex w-1/4 flex-col gap-1">
      <span className="h-1.5 rounded-full bg-fg-1" />
      <span className="h-1.5 rounded-full bg-bg-3" />
      <span className="h-1.5 rounded-full bg-bg-3" />
    </span>
    <span className="flex flex-1 flex-col gap-1.5">
      <span className="h-1.5 w-1/2 rounded-full bg-fg-2" />
      <span className="flex-1 rounded-sm bg-bg-2 ring-1 ring-border-1" />
    </span>
  </span>
);

/** The theme of this page, as three pictures. It is kept in this browser and not in config.toml. */
export function ThemeChoice() {
  const theme = useTheme();
  return (
    <div>
      <p id="page-theme">Theme</p>
      <p className="text-fg-2">The colours of this page. It is kept in this browser.</p>
      <RadioGroup.Root
        aria-labelledby="page-theme"
        value={theme}
        onValueChange={(next) => chooseTheme(next as Theme)}
        className="mt-3 grid max-w-md grid-cols-3 gap-3"
      >
        {CHOICES.map((choice) => (
          <RadioGroup.Item key={choice.theme} value={choice.theme} className="group flex flex-col gap-1.5 rounded-md text-left">
            <span className="relative block aspect-video w-full overflow-hidden rounded-md border border-border-2 group-data-[state=checked]:border-fg-1 group-data-[state=checked]:ring-1 group-data-[state=checked]:ring-fg-1">
              {choice.theme === "system" ? (
                <>
                  <Picture theme="light" />
                  <Picture theme="dark" className="[clip-path:polygon(60%_0,100%_0,100%_100%,40%_100%)]" />
                </>
              ) : (
                <Picture theme={choice.theme} />
              )}
            </span>
            <span className="text-fg-2 group-data-[state=checked]:text-fg-1">{choice.label}</span>
          </RadioGroup.Item>
        ))}
      </RadioGroup.Root>
    </div>
  );
}
