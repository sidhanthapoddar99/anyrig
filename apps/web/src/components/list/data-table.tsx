import { type ReactNode, useState } from "react";
import { cn } from "@/lib/utils";
import { Button } from "../ui/button";

const STEP = 50;

export interface Column<Row> {
  head: string;
  cell: (row: Row) => ReactNode;
  /** Numbers stand at the right, so they can be compared. */
  number?: boolean;
}

interface Props<Row> {
  /** What the list holds, for a screen reader. */
  label: string;
  /** The first one names the row. On a phone it becomes the row's title. */
  columns: Column<Row>[];
  rows: Row[];
  rowId: (row: Row) => string;
  /** Gives every column the same width, so the columns of several lists stand under each other. */
  even?: boolean;
}

/**
 * A list. On a phone each row becomes a block of names and values, because a wide table cannot be read
 * there. The roles are written out, because a table that is not laid out as one loses them.
 */
export function DataTable<Row>({ label, columns, rows, rowId, even = false }: Props<Row>) {
  const [shown, setShown] = useState(STEP);
  return (
    <div className="min-w-0">
      <div className="sm:overflow-x-auto">
        <table role="table" aria-label={label} className={cn("w-full text-left max-sm:block", even && "sm:table-fixed")}>
          <thead role="rowgroup" className="max-sm:sr-only">
            <tr role="row" className="border-b border-border-1">
              {columns.map(({ head, number }) => (
                <th
                  key={head}
                  role="columnheader"
                  scope="col"
                  className={cn("h-9 px-3 text-xs font-normal whitespace-nowrap text-fg-2", number && "text-right")}
                >
                  {head}
                </th>
              ))}
            </tr>
          </thead>
          <tbody role="rowgroup" className="max-sm:block">
            {rows.slice(0, shown).map((row) => (
              <tr
                key={rowId(row)}
                role="row"
                className="relative border-b border-border-1 transition-colors hover:bg-bg-2 max-sm:block max-sm:py-3"
              >
                {columns.map(({ head, cell, number }, place) => (
                  <td
                    key={head}
                    role="cell"
                    data-head={head}
                    className={cn(
                      "px-3 py-2.5 align-top max-sm:flex max-sm:gap-4 max-sm:px-1 max-sm:py-0.5",
                      place > 0 &&
                        "max-sm:before:w-24 max-sm:before:shrink-0 max-sm:before:text-fg-2 max-sm:before:content-[attr(data-head)]",
                      number && "text-right tabular-nums max-sm:text-left",
                    )}
                  >
                    <div className="min-w-0 wrap-anywhere">{cell(row)}</div>
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {rows.length > shown && (
        <Button className="mt-3" onClick={() => setShown(shown + STEP)}>
          Show {Math.min(STEP, rows.length - shown)} more of {rows.length}
        </Button>
      )}
    </div>
  );
}
