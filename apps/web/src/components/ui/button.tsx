import { cva, type VariantProps } from "class-variance-authority";
import type { ComponentProps } from "react";
import { cn } from "@/lib/utils";

/** How a button looks. A link that acts as one takes the same classes. */
export const buttonLook = cva(
  "inline-flex h-7 shrink-0 items-center justify-center gap-1.5 rounded-md px-2.5 text-sm whitespace-nowrap transition-colors disabled:opacity-50 [&_svg]:size-4 [&_svg]:shrink-0",
  {
    variants: {
      look: {
        main: "bg-main text-on-main hover:bg-main-hover",
        line: "border border-border-2 bg-bg-1 hover:bg-bg-3",
        bare: "text-fg-2 hover:bg-bg-3 hover:text-fg-1",
      },
      shape: { text: "", icon: "w-7 px-0" },
    },
    defaultVariants: { look: "line", shape: "text" },
  },
);

type Props = ComponentProps<"button"> & VariantProps<typeof buttonLook>;

export function Button({ look, shape, className, type = "button", ...rest }: Props) {
  return <button type={type} className={cn(buttonLook({ look, shape }), className)} {...rest} />;
}
