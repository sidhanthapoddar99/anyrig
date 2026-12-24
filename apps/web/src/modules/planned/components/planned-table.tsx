/**
 * The heads of a list that will stand here, over an empty frame. No row is invented. With little room the heads
 * wrap, so the whole plan can be seen. The roles are written out, because a table loses them when it is not laid
 * out as one.
 */
export const PlannedTable = ({ title, columns }: { title: string; columns: string[] }) => (
  <div role="region" aria-label={title} tabIndex={0} className="@container overflow-x-auto rounded-card border border-border-1">
    <table role="table" className="w-full text-left @max-2xl:block">
      <thead role="rowgroup" className="@max-2xl:block">
        <tr role="row" className="border-b border-border-1 bg-bg-2 @max-2xl:flex @max-2xl:flex-wrap @max-2xl:py-1">
          {columns.map((column) => (
            <th
              key={column}
              role="columnheader"
              scope="col"
              className="h-9 px-3 text-xs font-normal whitespace-nowrap text-fg-2 @max-2xl:h-auto @max-2xl:py-1"
            >
              {column}
            </th>
          ))}
        </tr>
      </thead>
      <tbody role="rowgroup" className="@max-2xl:block">
        <tr role="row" className="@max-2xl:block">
          <td role="cell" colSpan={columns.length} className="px-3 py-10 text-center text-fg-2 @max-2xl:block">
            Nothing yet
          </td>
        </tr>
      </tbody>
    </table>
  </div>
);
