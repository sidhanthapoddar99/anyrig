import { type ReactNode, useState } from "react";
import { cn } from "@/lib/utils";
import { Button } from "../ui/button";

const STEP = 50;

const ROOM = { little: "@container/little", some: "@container/some", much: "@container/much", most: "@container/most" };

export interface Column<Row> {
  head: string;
  cell: (row: Row) => ReactNode;
  /** Numbers stand at the right, so they can be compared, and never break. */
  number?: boolean;
}

interface Props<Row> {
  /** What the list holds, for a screen reader. */
  label: string;
  /** The first one names the row. In a block it becomes the title. */
  columns: Column<Row>[];
  rows: Row[];
  rowId: (row: Row) => string;
  /** Gives every column the same width, so the columns of several lists stand under each other. */
  even?: boolean;
  /** How much room the columns need side by side. With less, each row becomes a block. */
  needs?: keyof typeof ROOM;
}

/**
 * A list. With too little room each row becomes a block of names and values, side by side where they fit, because a squeezed table breaks
 * its prices and times. The roles are written out, because a table that is not laid out as one loses them.
 */
export function DataTable<Row>({ label, columns, rows, rowId, even = false, needs = "some" }: Props<Row>) {
  const [shown, setShown] = useState(STEP);
  return (
    <div className={cn("min-w-0", ROOM[needs])}>
      <div className="overflow-x-auto stacked:overflow-visible">
        <table role="table" aria-label={label} className={cn("w-full text-left stacked:block", even && "table-fixed")}>
          <thead role="rowgroup" className="stacked:sr-only">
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
          <tbody role="rowgroup" className="stacked:block">
            {rows.slice(0, shown).map((row) => (
              <tr
                key={rowId(row)}
                role="row"
                className="relative border-b border-border-1 transition-colors hover:bg-bg-2 stacked:block stacked:py-3 beside:grid beside:grid-cols-[repeat(auto-fill,minmax(15rem,1fr))]"
              >
                {columns.map(({ head, cell, number }, place) => (
                  <td
                    key={head}
                    role="cell"
                    data-head={head}
                    className={cn(
                      "px-3 py-2.5 align-top stacked:flex stacked:gap-4 stacked:px-1 stacked:py-0.5 beside:gap-2 beside:pr-0",
                      place === 0 && "beside:col-span-full",
                      place > 0 &&
                        "stacked:before:w-24 stacked:before:shrink-0 stacked:before:text-fg-2 stacked:before:content-[attr(data-head)] beside:before:w-23",
                      number && "text-right tabular-nums stacked:text-left",
                    )}
                  >
                    <div className={cn("flex-1", !number && "min-w-24 wrap-anywhere")}>{cell(row)}</div>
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
