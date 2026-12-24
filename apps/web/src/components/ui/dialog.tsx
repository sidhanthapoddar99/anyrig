import { AlertDialog, Dialog as Base } from "radix-ui";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";
import { buttonLook } from "./button";

const VEIL = "fixed inset-0 z-40 bg-bg-veil";
const BOX = "fixed left-1/2 z-50 w-[calc(100%-2rem)] -translate-x-1/2 rounded-card border border-border-2 bg-bg-float";

interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** What it is, for a screen reader. */
  title: string;
  children: ReactNode;
}

/** A box near the top, over the page. */
export function TopDialog({ open, onOpenChange, title, children }: DialogProps) {
  return (
    <Base.Root open={open} onOpenChange={onOpenChange}>
      <Base.Portal>
        <Base.Overlay className={VEIL} />
        <Base.Content aria-describedby={undefined} className={cn(BOX, "top-16 max-w-xl overflow-hidden")}>
          <Base.Title className="sr-only">{title}</Base.Title>
          {children}
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

/** A drawer from the left, for the menu on a phone. */
export function Drawer({ open, onOpenChange, title, children }: DialogProps) {
  return (
    <Base.Root open={open} onOpenChange={onOpenChange}>
      <Base.Portal>
        <Base.Overlay className={VEIL} />
        <Base.Content
          aria-describedby={undefined}
          className="fixed inset-y-0 left-0 z-50 flex w-72 max-w-full flex-col border-r border-border-1 bg-bg-1"
        >
          <Base.Title className="sr-only">{title}</Base.Title>
          {children}
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

interface ConfirmProps {
  open: boolean;
  title: string;
  children: ReactNode;
  /** What the button that goes on says. */
  yes: string;
  onYes: () => void;
  onNo: () => void;
}

/** Asks before something that a person may not want. The careful answer has the focus. */
export function Confirm({ open, title, children, yes, onYes, onNo }: ConfirmProps) {
  return (
    <AlertDialog.Root open={open} onOpenChange={(next) => !next && onNo()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={VEIL} />
        <AlertDialog.Content className={cn(BOX, "top-1/2 max-w-md -translate-y-1/2 p-5")}>
          <AlertDialog.Title className="text-heading">{title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-2 text-fg-2">{children}</AlertDialog.Description>
          <div className="mt-5 flex justify-end gap-2">
            <AlertDialog.Cancel className={buttonLook()}>Cancel</AlertDialog.Cancel>
            <AlertDialog.Action className={buttonLook({ look: "main" })} onClick={onYes}>
              {yes}
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
