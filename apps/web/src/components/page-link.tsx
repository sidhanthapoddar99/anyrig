import { Link } from "@tanstack/react-router";
import type { ComponentProps } from "react";

type Props = Omit<ComponentProps<typeof Link>, "to"> & {
  /** An address such as `/servers/past`. The menu comes from the service, so no type can know them all: a
   * test looks up every address that is written in the source. */
  to: string;
};

export const PageLink = (props: Props) => <Link {...props} />;
