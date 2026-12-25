import { CopyText } from "@/components/copy-text";
import { Facts } from "@/components/facts";
import { type Column, DataTable } from "@/components/list/data-table";
import { Part } from "@/components/page";
import { PageLink } from "@/components/page-link";
import { buttonLook } from "@/components/ui/button";
import type { Chosen, Machine, Skipped } from "@/lib/api";
import { money } from "@/lib/money";
import { CAPACITIES, type StartForm } from "@/lib/start-fields";
import { changeForm } from "@/lib/stores/start-form";

const known = (micros: number | null) => (micros === null ? "not known" : money(micros));

/** What the job is besides its machine. The price was worked out for it, so it goes into the form too. */
export type JobOf = Pick<StartForm, "time" | "traffic_out">;

/** The form of a new server for this machine. `or` is there when the same one on demand will do too. */
export function formOf(machine: Machine, job: JobOf, or: "any" | null = null): Partial<StartForm> | null {
  const { account, region, server_type, capacity } = machine;
  if (!account || !region || !server_type || !capacity) return null;
  return { account, region, server_type, capacity: or ?? capacity, ...job };
}

/** Puts the machine into the form of a new server. Nothing starts there without a yes. */
function ToForm({ machine, job, look, or }: { machine: Machine; job: JobOf; look: "main" | "line"; or?: "any" | null }) {
  const form = formOf(machine, job, or);
  if (!form) return null;
  return (
    <PageLink to="/servers/start" className={buttonLook({ look })} onClick={() => changeForm(form)}>
      Put it into the form
    </PageLink>
  );
}

const COLUMNS: Column<Skipped>[] = [
  { head: "Machine", cell: ({ machine }) => machine.server_type ?? machine.name },
  { head: "Account", cell: ({ machine }) => machine.account ?? "none" },
  { head: "Region", cell: ({ machine }) => machine.region ?? "none" },
  { head: "Cost", number: true, cell: ({ expected }) => known(expected) },
  { head: "Why not", cell: ({ why }) => why },
];

/** The machine that fits best, the next best, and what could not run the job. */
export function Choice({ chosen, job }: { chosen: Chosen; job: JobOf }) {
  const { machine, expected, most, reason, command, next, left_out, own_servers, notes } = chosen;
  const counts = Object.entries(left_out.counts).map(([why, count]) => `${count} ${why}`);
  return (
    <div className="flex flex-col gap-6">
      <Part title={machine.name}>
        <p className="wrap-anywhere">{reason}</p>
        <Facts
          facts={[
            ["Region", machine.region],
            ["How it is paid", machine.capacity && CAPACITIES[machine.capacity]],
            ["Whose machine", machine.host],
            ["Expected cost", known(expected)],
            ["Most it can cost", known(most)],
          ]}
        />
        {command && <CopyText text={command} what="the command" />}
        <div>
          <ToForm machine={machine} job={job} look="main" or={chosen.falls_back ? "any" : null} />
        </div>
      </Part>
      {next && (
        <Part title="The next best">
          <p className="wrap-anywhere">{next.says}</p>
          {next.command && <CopyText text={next.command} what="the command for the next best" />}
          <div>
            <ToForm machine={next.machine} job={job} look="line" />
          </div>
        </Part>
      )}
      {(left_out.accounts.length > 0 || notes.length > 0) && (
        <ul className="text-fg-2 wrap-anywhere">
          {left_out.accounts.map(({ account, says, fix }) => (
            <li key={`${account} ${says}`}>
              {account}: {says}. {fix}
            </li>
          ))}
          {notes.map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}
      {own_servers.length > 0 && (
        <Part title="Your own servers">
          <p className="text-fg-2">They are not in the choice, and nobody looked whether they are busy.</p>
          <Facts facts={own_servers.map((one) => [one.name, one.price])} />
        </Part>
      )}
      {left_out.cheapest.length > 0 && (
        <Part title="What could not run it">
          <p className="text-fg-2">{counts.join(", ")}. These are the cheapest of them.</p>
          <DataTable
            label="What could not run it"
            columns={COLUMNS}
            rows={left_out.cheapest}
            rowId={({ machine: its, why }) => `${its.name} ${its.region} ${its.capacity} ${why}`}
          />
        </Part>
      )}
    </div>
  );
}
