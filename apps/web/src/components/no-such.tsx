import { PageLink } from "@/components/page-link";
import { SearchX } from "lucide-react";
import { Empty } from "./empty";
import { Page } from "./page";
import { buttonLook } from "./ui/button";

/** An address that leads to nothing. `listed` is the page that lists what there is. */
export function NoSuch({ what, listed }: { what: string; listed: string }) {
  return (
    <Page title={`No such ${what}`} width="overview">
      <Empty
        icon={SearchX}
        title={`This ${what} does not exist`}
        action={
          <PageLink to={listed} className={buttonLook({ look: "main" })}>
            {listed === "/" ? "Go to the first page" : "See all"}
          </PageLink>
        }
      >
        The address may be wrong, or it is from another computer or an older anyrig.
      </Empty>
    </Page>
  );
}
