import type { ReactNode } from "react";
import { Refusal } from "@/components/refusal";
import type { ServiceError } from "@/lib/api";
import { FIELDS, type FieldName } from "@/lib/start-fields";

/** The IDs of the texts of a field, for its control. */
export const idsOf = (name: FieldName) => ({
  id: `start-${name}`,
  title: `start-${name}-title`,
  says: `start-${name}-help start-${name}-wrong`,
});

interface Props {
  name: FieldName;
  /** Why the service does not take what stands in it. */
  wrong: ServiceError | null;
  children: ReactNode;
}

/** One field: what it is at the left, its control at the right, and what is wrong with it right below that. */
export function Field({ name, wrong, children }: Props) {
  const { title, help } = FIELDS[name];
  const ids = idsOf(name);
  return (
    <div className="grid gap-x-6 gap-y-1.5 @md:grid-cols-2">
      <div>
        <label id={ids.title} htmlFor={ids.id} className="block">
          {title}
        </label>
        <p id={`start-${name}-help`} className="text-xs text-fg-2">
          {help}
        </p>
      </div>
      <div className="min-w-0">
        {children}
        <div id={`start-${name}-wrong`} className="mt-1 text-xs">
          <Refusal why={wrong} />
        </div>
      </div>
    </div>
  );
}
