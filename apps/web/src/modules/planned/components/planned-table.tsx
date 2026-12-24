/** The heads of a list that will stand here, over an empty frame. No row is invented. */
export const PlannedTable = ({ title, columns }: { title: string; columns: string[] }) => (
  <div role="region" aria-label={title} tabIndex={0} className="overflow-x-auto rounded-card border border-border-1">
    <table className="w-full text-left">
      <thead>
        <tr className="border-b border-border-1 bg-bg-2">
          {columns.map((column) => (
            <th key={column} scope="col" className="h-9 px-3 text-xs font-normal whitespace-nowrap text-fg-2">
              {column}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        <tr>
          <td colSpan={columns.length} className="px-3 py-10 text-center text-fg-2">
            Nothing yet
          </td>
        </tr>
      </tbody>
    </table>
  </div>
);
