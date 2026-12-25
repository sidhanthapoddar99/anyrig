import { useId, useState } from "react";
import { Asked } from "@/components/asked";
import { ConfigProblem } from "@/components/config-problem";
import { MonthSelect } from "@/components/month-select";
import { Page, Part } from "@/components/page";
import { Select } from "@/components/ui/select";
import { readReport } from "@/lib/api";
import { useLook } from "@/lib/hooks/use-look";
import type { PageProps } from "@/lib/page-props";
import { Export } from "./components/export";
import { ReportTable } from "./components/report-table";

const BY = ["project", "account", "provider", "server", "type", "region", "asker", "day", "month"];

/** Where the time and the money of a month went. It is anyrig's own count and asks no provider. */
export function Reports({ page }: PageProps) {
  const id = useId();
  const [month, setMonth] = useState("");
  const [by, setBy] = useState("project");
  const look = useLook(["report", month, by], (signal) => readReport({ month, by }, signal));
  return (
    <Page title={page.title} question={page.question}>
      <ConfigProblem />
      <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
        <MonthSelect value={month} onChange={setMonth} />
        <div className="flex items-center gap-2">
          <span id={id} className="text-fg-2">
            By
          </span>
          <Select labelledBy={id} value={by} options={BY.map((value) => ({ value, label: value }))} onChange={setBy} />
        </div>
      </div>
      <Asked look={look} asking="Adding it up." />
      {look.said && <ReportTable said={look.said} />}
      <Part title="Take it along">
        <Export month={month} by={by} />
      </Part>
    </Page>
  );
}
