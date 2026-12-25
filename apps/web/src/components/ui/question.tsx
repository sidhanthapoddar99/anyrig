import { AlertDialog } from "radix-ui";
import { type FormEvent, type ReactNode, useRef } from "react";
import { calmPress, useCalmYes } from "@/lib/hooks/use-calm-yes";
import { cn } from "@/lib/utils";
import { Button, buttonLook } from "./button";
import { BOX, useFocusBack, VEIL } from "./dialog";

interface Props {
  title: string;
  children: ReactNode;
  /** What the button that goes on says. */
  yes: string;
  /** Whether everything stands there that it needs. */
  ready: boolean;
  /** True while the answer is on its way. */
  sending: boolean;
  onYes: () => void;
  onNo: () => void;
  /** What Enter does in the text field. By default it only goes on to the button. */
  onEnter?: () => void;
}

/**
 * A question that wants something typed first. It opens when it is drawn, with the focus in its text field. A
 * click beside it does not close it, because what was typed would be lost.
 */
export function Question({ title, children, yes, ready, sending, onYes, onNo, onEnter }: Props) {
  const { onCloseAutoFocus, onOpenAutoFocus } = useFocusBack();
  const calm = useCalmYes(true);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const enter = (event: FormEvent) => {
    event.preventDefault();
    if (!ready || sending) return;
    if (onEnter) onEnter();
    else button.current?.focus();
  };
  return (
    <AlertDialog.Root open onOpenChange={(open) => !open && onNo()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={VEIL} />
        <AlertDialog.Content
          ref={box}
          aria-describedby={undefined}
          onKeyDownCapture={calmPress}
          onCloseAutoFocus={onCloseAutoFocus}
          onOpenAutoFocus={(event) => {
            onOpenAutoFocus();
            event.preventDefault();
            box.current?.querySelector("input")?.focus();
          }}
          className={cn(BOX, "top-1/2 max-h-[calc(100dvh-2rem)] max-w-md -translate-y-1/2 overflow-y-auto p-5")}
        >
          <AlertDialog.Title className="text-heading wrap-anywhere">{title}</AlertDialog.Title>
          <form onSubmit={enter} className="mt-3 flex flex-col gap-4">
            {children}
            <div className="flex justify-end gap-2">
              <AlertDialog.Cancel className={buttonLook()}>Cancel</AlertDialog.Cancel>
              {/* No submit button: Enter in the text field is told apart from a press of this one. */}
              <Button ref={button} look="main" disabled={!ready || sending} onClick={calm(onYes)}>
                {yes}
              </Button>
            </div>
          </form>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
