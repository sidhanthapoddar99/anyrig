import { PageLink } from "@/components/page-link";
import { useSnapshot } from "@/lib/hooks/use-snapshot";
import { spent } from "@/lib/limits";
import { count } from "@/lib/utils";

/** What stays at a provider without a server. It costs money too, so it stands here also when nobody can read it. */
export function Stays() {
  const { kept, spending } = useSnapshot();
  const open = kept.filter((one) => one.open);
  if (open.length === 0 && !spending.kept_at_least) return null;
  const what =
    open.length === 0
      ? "something that cannot be read here, at a cost that is not known"
      : `${count(open.length, "bucket, snapshot or image", "buckets, snapshots and images")}, ${spent(spending.kept_per_month, spending.kept_at_least)} a month`;
  return (
    <p className="text-fg-2">
      Kept without a server: {what}.{" "}
      <PageLink to={`/storage/${open[0]?.what ?? "bucket"}s`} className="text-fg-1 underline underline-offset-2">
        See them
      </PageLink>
    </p>
  );
}
