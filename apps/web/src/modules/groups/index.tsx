import { Boxes } from "lucide-react";
import { useState } from "react";
import { Ending } from "@/components/act/ending";
import { Empty } from "@/components/empty";
import { Facts } from "@/components/facts";
import { OpenServers } from "@/components/list/servers";
import { Distance, Moment } from "@/components/moment";
import { Page, Part } from "@/components/page";
import { PageLink } from "@/components/page-link";
import { Tag } from "@/components/badge";
import { Button, buttonLook } from "@/components/ui/button";
import type { Group } from "@/lib/api";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { money, price } from "@/lib/money";
import type { PageProps } from "@/lib/page-props";
import { count } from "@/lib/utils";

/** Servers that belong together: those with one value of the label `group`. */
export function Groups({ page }: PageProps) {
  const { groups } = useSnapshot();
  return (
    <Page title={page.title} question={page.question}>
      {groups.length === 0 && (
        <Empty
          icon={Boxes}
          title="No open servers belong together"
          action={
            <PageLink to="/servers/start" className={buttonLook()}>
              Start several
            </PageLink>
          }
        >
          Those that are started together do, and those with one value of the label group.
        </Empty>
      )}
      {groups.map((group) => (
        <Together key={group.name} group={group} />
      ))}
    </Page>
  );
}

const known = (amount: number | null) => (amount === null ? "not known" : money(amount));

function Together({ group }: { group: Group }) {
  const { servers: all } = useSnapshot();
  const [ending, setEnding] = useState<string[] | null>(null);
  const servers = group.servers.flatMap((id) => all.find((server) => server.id === id) ?? []);
  const ours = servers.filter((server) => server.open && server.mine).map((server) => server.id);
  const open = `${group.open_servers} open`;
  return (
    <Part
      title={group.name}
      side={ours.length > 0 && <Button onClick={() => setEnding(ours)}>End {count(ours.length, "server")}</Button>}
    >
      <Facts
        facts={[
          ["Servers", group.asked === null ? open : `${open}, and ${group.asked} were asked for`],
          [
            "The first ends",
            <span key="end">
              <Moment at={group.first_end} /> (<Distance at={group.first_end} />)
            </span>,
          ],
          ["Cost so far", known(group.cost_so_far)],
          ["Most", `${known(group.most_it_can_cost)} until their ends`],
          ["Price", `${price(group.price_per_hour)}/h`],
          ["Label", <Tag key="label">group: {group.name}</Tag>],
        ]}
      />
      <OpenServers servers={servers} label={`Servers of ${group.name}`} />
      {ending && <Ending ids={ending} onNo={() => setEnding(null)} />}
    </Part>
  );
}
