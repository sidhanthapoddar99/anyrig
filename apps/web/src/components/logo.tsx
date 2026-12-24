import dark from "@assets/logo-dark.svg";
import light from "@assets/logo-light.svg";
import { cn } from "@/lib/utils";

/** The octopus: black on a light page, white on a dark one. Its size comes from the caller. */
export function Logo({ className }: { className?: string }) {
  return (
    <>
      <img src={light} alt="" className={cn("dark:hidden", className)} />
      <img src={dark} alt="" className={cn("hidden dark:block", className)} />
    </>
  );
}
