import { CircleCheck } from "lucide-react";
import { useNotice } from "@/lib/stores/notice";

/** The small notice at the bottom. The box is always there, so a screen reader hears what comes into it. */
export function Notice() {
  const notice = useNotice();
  return (
    <div role="status" className="pointer-events-none fixed inset-x-0 bottom-4 z-50 flex justify-center px-4">
      {notice && (
        <p key={notice.id} className="flex items-center gap-2 rounded-md bg-main px-3 py-2 text-on-main">
          <CircleCheck className="size-4" aria-hidden />
          {notice.text}
        </p>
      )}
    </div>
  );
}
