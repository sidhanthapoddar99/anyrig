import type { Row } from "@/lib/api";
import { LockedSwitch } from "./locked-switch";

interface Props {
  title: string;
  columns: string[];
  rows: Row[];
}

/** Permissions with a switch for each column, such as "direct" and "indirect". */
export const LockedSwitches = ({ title, columns, rows }: Props) => (
  <table aria-label={title} className="w-full text-left">
    <thead>
      <tr className="border-b border-border-1">
        <th scope="col" className="pb-2 font-normal">
          <span className="sr-only">Permission</span>
        </th>
        {columns.map((column) => (
          <th key={column} scope="col" className="w-20 pb-2 pl-3 text-xs font-normal text-fg-2">
            {column}
          </th>
        ))}
      </tr>
    </thead>
    <tbody>
      {rows.map((row) => (
        <tr key={row.name} className="border-b border-border-1 align-top last:border-b-0">
          <th scope="row" className="py-3 font-normal">
            {row.name}
            <span className="block text-fg-2">{row.what}</span>
          </th>
          {row.starts.map((starts, place) => (
            <td key={columns[place]} className="py-3 pl-3">
              <LockedSwitch label={`${row.name}, ${columns[place]}`} starts={starts} />
            </td>
          ))}
        </tr>
      ))}
    </tbody>
  </table>
);
