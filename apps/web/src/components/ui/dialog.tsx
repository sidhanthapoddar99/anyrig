import { AlertDialog, Dialog as Base } from "radix-ui";
import { type ReactNode, useRef } from "react";
import { calmPress, useCalmYes } from "@/lib/hooks/use-calm-yes";
import { cn } from "@/lib/utils";
import { buttonLook } from "./button";

export const VEIL = "fixed inset-0 z-40 bg-bg-veil";
export const BOX = "fixed left-1/2 z-50 w-[calc(100%-2rem)] -translate-x-1/2 rounded-card border border-border-2 bg-bg-float";

/** Gives the focus back to where it was. Radix does so only for a dialog that has a button of its own. */
export function useFocusBack() {
  const before = useRef<Element | null>(null);
  return {
    onOpenAutoFocus: () => {
      before.current = document.activeElement;
    },
    onCloseAutoFocus: (event: Event) => {
      event.preventDefault();
      if (before.current instanceof HTMLElement) before.current.focus();
    },
  };
}

interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** What it is, for a screen reader. */
  title: string;
  children: ReactNode;
}

/** A box near the top, over the page. */
export function TopDialog({ open, onOpenChange, title, children }: DialogProps) {
  const focus = useFocusBack();
  return (
    <Base.Root open={open} onOpenChange={onOpenChange}>
      <Base.Portal>
        <Base.Overlay className={VEIL} />
        <Base.Content {...focus} aria-describedby={undefined} className={cn(BOX, "top-16 max-w-xl overflow-hidden")}>
          <Base.Title className="sr-only">{title}</Base.Title>
          {children}
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

/** A drawer from the left, for the menu on a phone. */
export function Drawer({ open, onOpenChange, title, children }: DialogProps) {
  const focus = useFocusBack();
  return (
    <Base.Root open={open} onOpenChange={onOpenChange}>
      <Base.Portal>
        <Base.Overlay className={VEIL} />
        <Base.Content
          {...focus}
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
  const focus = useFocusBack();
  const calm = useCalmYes(open);
  return (
    <AlertDialog.Root open={open} onOpenChange={(next) => !next && onNo()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={VEIL} />
        <AlertDialog.Content {...focus} onKeyDownCapture={calmPress} className={cn(BOX, "top-1/2 max-w-md -translate-y-1/2 p-5")}>
          <AlertDialog.Title className="text-heading">{title}</AlertDialog.Title>
          <AlertDialog.Description className="mt-2 text-fg-2 wrap-break-word">{children}</AlertDialog.Description>
          <div className="mt-5 flex justify-end gap-2">
            <AlertDialog.Cancel className={buttonLook()}>Cancel</AlertDialog.Cancel>
            <AlertDialog.Action className={buttonLook({ look: "main" })} onClick={calm(onYes)}>
              {yes}
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
