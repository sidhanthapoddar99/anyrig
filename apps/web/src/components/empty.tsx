import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

interface Props {
  icon: LucideIcon;
  title: string;
  children?: ReactNode;
  /** One button or one command, when something can be done about it. */
  action?: ReactNode;
}

/** A list with nothing in it: a frame with a drawing, a title, one sentence and one thing to do. */
export function Empty({ icon: Icon, title, children, action }: Props) {
  return (
    <div className="flex flex-col items-center rounded-card border border-border-1 px-6 py-12 text-center">
      <span className="mb-4 flex size-12 items-center justify-center rounded-full bg-bg-3">
        <Icon className="size-5 text-fg-2" aria-hidden />
      </span>
      <p className="text-heading">{title}</p>
      {children && <p className="mt-1 max-w-md text-fg-2">{children}</p>}
      {action && <div className="mt-4 max-w-full">{action}</div>}
    </div>
  );
}
