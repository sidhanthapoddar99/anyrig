import { useQuery } from "@tanstack/react-query";
import { type Job, jobsQuery, type Menu, menuQuery, type Snapshot, snapshotQuery } from "@/lib/api";

/** The numbers. Only for what stands inside the gate, which draws nothing before they are there. */
export function useSnapshot(): Snapshot {
  const { data } = useQuery(snapshotQuery);
  if (!data) throw new Error("There are no numbers yet");
  return data;
}

/** What pages asked the service for lately, newest first. */
export function useJobs(): Job[] {
  return useQuery(jobsQuery).data ?? NO_JOBS;
}
const NO_JOBS: Job[] = [];

/** The menu. Only inside the gate, as the numbers. */
export function useMenu(): Menu {
  const { data } = useQuery({ ...menuQuery, enabled: false });
  if (!data) throw new Error("There is no menu yet");
  return data;
}

/** The provider's name for people, such as "Google Cloud" for `google-cloud`. */
export function useProviderTitle(): (name: string) => string {
  const { providers } = useSnapshot();
  return (name) => providers.find((provider) => provider.name === name)?.title ?? name;
}
