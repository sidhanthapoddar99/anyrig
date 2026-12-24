import dark from "@assets/logo-dark.svg";
import light from "@assets/logo-light.svg";

/** The octopus, black on a light page and white on a dark one, by the system setting. */
export function Logo() {
  return (
    <picture>
      <source srcSet={dark} media="(prefers-color-scheme: dark)" />
      <img src={light} alt="" className="size-40" />
    </picture>
  );
}
