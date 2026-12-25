// The names in the program's own schemas against the names this page reads. A renamed or a new value then
// fails here, and not on a person's screen.
import { expect, test } from "vitest";
import accountsSchema from "../../../../anyrig/schemas/accounts.json";
import chooseSchema from "../../../../anyrig/schemas/choose.json";
import billSchema from "../../../../anyrig/schemas/bill.json";
import costSchema from "../../../../anyrig/schemas/cost.json";
import creditChangedSchema from "../../../../anyrig/schemas/credit-changed.json";
import creditsSchema from "../../../../anyrig/schemas/credits.json";
import endQuoteSchema from "../../../../anyrig/schemas/end-quote.json";
import everythingSchema from "../../../../anyrig/schemas/everything.json";
import extendQuoteSchema from "../../../../anyrig/schemas/extend-quote.json";
import fleetSchema from "../../../../anyrig/schemas/fleet.json";
import liveSchema from "../../../../anyrig/schemas/live.json";
import modelSchema from "../../../../anyrig/schemas/model.json";
import offersSchema from "../../../../anyrig/schemas/offers.json";
import ownServersSchema from "../../../../anyrig/schemas/own-servers.json";
import pagesAnswer from "../../../../anyrig/schemas/samples/pages.json";
import poolPlanSchema from "../../../../anyrig/schemas/pool-plan.json";
import poolsSchema from "../../../../anyrig/schemas/pools.json";
import pricesSchema from "../../../../anyrig/schemas/prices.json";
import regionsSchema from "../../../../anyrig/schemas/regions.json";
import runUseSchema from "../../../../anyrig/schemas/run-use.json";
import samplesSchema from "../../../../anyrig/schemas/samples.json";
import snapshotSchema from "../../../../anyrig/schemas/snapshot.json";
import savedSchema from "../../../../anyrig/schemas/report-saved.json";
import startQuoteSchema from "../../../../anyrig/schemas/start-quote.json";
import stillBillingSchema from "../../../../anyrig/schemas/still-billing.json";
import typesSchema from "../../../../anyrig/schemas/types.json";
import usageSchema from "../../../../anyrig/schemas/usage.json";
import { endQuote, endRow, extendQuote, filled, startQuote } from "./actions";
import { alternative, askedRegions, cheapGpu, chosen, machine, prices, priceView, region, regions, skipped } from "./catalog";
import { fleet, member, model, numbers, pool, poolPlan, task } from "./fleets";
import { fact, job, live } from "./live";
import { called, checked, held, holding, listing, offered, trouble } from "./looks";
import { menu } from "./menu";
import { accountCredits, bills, comparison, credit, creditChanged, credits, gap as billGap, net, report, reportRow, saved, thingBill, shown, stillBilling, thing } from "./money";
import { figures, gap, sample, sampled, summary } from "./samples";
import { project, snapshot, specs, together } from "./snapshot";
import { hour, runReport, serversUse, serverUse } from "./usage";

const $defs = snapshotSchema.$defs as object as Record<string, { properties?: object }>;
const { shape } = snapshot;

test.each([
  ["Snapshot", shape],
  ["Computer", shape.computer.shape],
  ["ServiceView", shape.service.shape],
  ["WorkView", shape.service.shape.work.element.shape],
  ["ServerView", shape.servers.element.shape],
  ["Group", together.shape],
  ["StartedFor", shape.servers.element.shape.started_for.def.in.def.innerType.def.innerType.shape],
  ["WaitingView", shape.waiting.element.shape],
  ["GroupView", shape.groups.element.shape],
  ["KeptView", shape.kept.element.shape],
  ["RunView", shape.runs.element.shape],
  ["CopyView", shape.copies.element.shape],
  ["Spending", shape.spending.shape],
  ["Day", shape.spending.shape.days.element.shape],
  ["Share", shape.spending.shape.by_account.element.shape],
  ["Limit", shape.limits.element.shape],
  ["ProviderView", shape.providers.element.shape],
  ["AccountView", shape.accounts.element.shape],
  ["OwnServerView", shape.own_servers.element.shape],
  ["Settings", shape.settings.shape],
  ["SettingView", shape.settings.shape.fields.element.def.left.shape],
  ["Setting", shape.settings.shape.in_force.element.shape],
  ["Problem", shape.problems.element.shape],
  ["Project", project.shape],
])("reads every value of %s", (name, read) => {
  expect(Object.keys(read).toSorted()).toEqual(Object.keys($defs[name]?.properties ?? {}).toSorted());
});

test("reads the menu that the program gives", () => {
  expect(menu.safeParse(pagesAnswer.result).error).toBeUndefined();
});

const values = (schema: { $defs: object }, name: string) =>
  Object.keys((schema.$defs as Record<string, { properties?: object }>)[name]?.properties ?? {}).toSorted();
const failure = job.shape.failure.def.in.def.innerType.def.innerType;

test.each([
  ["Live", liveSchema, live.shape],
  ["Job", liveSchema, job.shape],
  ["Step", liveSchema, job.shape.steps.element.shape],
  ["Fact", liveSchema, fact.shape],
  ["Failure", liveSchema, failure.shape],
  ["Left", liveSchema, failure.shape.left.shape],
  ["Offered", offersSchema, offered.shape],
  ["Has", offersSchema, offered.shape.has.shape],
  ["Specs", offersSchema, specs.shape],
  ["Gpus", offersSchema, specs.shape.gpus.def.in.def.innerType.def.innerType.shape],
  ["Listing", typesSchema, listing.shape],
  ["Offered", typesSchema, offered.shape],
  ["Asked", typesSchema, listing.shape.asked.element.shape],
  ["Chosen", chooseSchema, chosen.shape],
  ["Machine", chooseSchema, machine.shape],
  ["Alternative", chooseSchema, alternative.shape],
  ["Skipped", chooseSchema, skipped.shape],
  ["LeftOut", chooseSchema, chosen.shape.left_out.shape],
  ["Account", chooseSchema, chosen.shape.left_out.shape.accounts.element.shape],
  ["OwnServer", chooseSchema, chosen.shape.own_servers.element.shape],
  // One that is missing here would be lost between the quote and the start.
  ["Form", startQuoteSchema, filled.shape],
  ["Regions", regionsSchema, regions.shape],
  ["RegionView", regionsSchema, region.shape],
  ["AskedRegions", regionsSchema, askedRegions.shape],
  ["CheapGpu", regionsSchema, cheapGpu.shape],
  ["Prices", pricesSchema, prices.shape],
  ["PriceView", pricesSchema, priceView.shape],
  ["PriceProblem", pricesSchema, prices.shape.problems.element.shape],
  ["Checked", accountsSchema, checked.shape],
  ["Trouble", ownServersSchema, trouble.shape],
  ["Called", accountsSchema, called.shape],
  ["Holding", everythingSchema, holding.shape],
  ["Held", everythingSchema, held.shape],
  ["EndQuote", endQuoteSchema, endQuote.shape],
  ["EndRow", endQuoteSchema, endRow.shape],
  ["RunSamples", samplesSchema, sampled.shape],
  ["SampleView", samplesSchema, sample.shape],
  ["Gap", samplesSchema, gap.shape],
  ["Summary", samplesSchema, summary.shape],
  ["Amount", samplesSchema, figures.shape],
  ["Percent", samplesSchema, figures.shape],
  ["Bills", billSchema, bills.shape],
  ["Comparison", billSchema, comparison.shape],
  ["Gap", billSchema, billGap.shape],
  ["Net", billSchema, net.shape],
  ["ThingBill", billSchema, thingBill.shape],
  ["Credits", creditsSchema, credits.shape],
  ["AccountCredits", creditsSchema, accountCredits.shape],
  ["CreditView", creditsSchema, credit.shape],
  ["Shown", creditsSchema, shown.shape],
  ["CreditChanged", creditChangedSchema, creditChanged.shape],
  ["StillBilling", stillBillingSchema, stillBilling.shape],
  ["Thing", stillBillingSchema, thing.shape],
  ["Report", costSchema, report.shape],
  ["ReportRow", costSchema, reportRow.shape],
  ["UnitsUsed", costSchema, reportRow.shape.units.element.shape],
  ["Saved", savedSchema, saved.shape],
  ["Waiting", costSchema, reportRow.shape.waiting.def.in.def.innerType.def.innerType.shape],
  ["FleetView", fleetSchema, fleet.shape],
  ["Tally", fleetSchema, fleet.shape.tasks.shape],
  ["MemberView", fleetSchema, member.shape],
  ["TaskView", fleetSchema, task.shape],
  ["PoolView", poolsSchema, pool.shape],
  ["WaitingView", poolsSchema, pool.shape.waiting.element.shape],
  ["PlanView", poolPlanSchema, poolPlan.shape],
  ["ModelView", modelSchema, model.shape],
  ["SampleView", modelSchema, numbers.shape],
])("reads every value of %s", (name, schema, read) => {
  expect(values(schema, name)).not.toEqual([]);
  expect(Object.keys(read).toSorted()).toEqual(values(schema, name));
});

// These have more for programs than a page shows, such as every value in bytes beside its words.
test.each([
  ["ServersUse", usageSchema, serversUse.shape],
  ["ServerUse", usageSchema, serverUse.shape],
  ["Stands", usageSchema, serverUse.shape.stands.shape],
  ["Words", usageSchema, serverUse.shape.words.shape],
  ["HourView", usageSchema, hour.shape],
  ["HourWords", usageSchema, hour.shape.words.shape],
  ["RunReport", runUseSchema, runReport.shape],
])("reads no value that %s does not have", (name, schema, read) => {
  expect(values(schema, name)).toEqual(expect.arrayContaining(Object.keys(read)));
});

const without = (names: string[]) => names.filter((name) => name !== "plan");

test("reads of a plan only its words, because the program writes those", () => {
  expect(Object.keys(startQuote.shape).toSorted()).toEqual(without(values(startQuoteSchema, "StartQuote")));
  expect(Object.keys(extendQuote.shape).toSorted()).toEqual(without(values(extendQuoteSchema, "ExtendQuote")));
});

interface Words {
  oneOf?: { const?: string; enum?: string[] }[];
  enum?: string[];
}

function all(name: string, schema: { $defs: object } = liveSchema): string[] {
  const { oneOf = [], enum: plain = [] } = (schema.$defs as Record<string, Words>)[name] ?? {};
  return [...plain, ...oneOf.flatMap((one) => one.enum ?? one.const ?? [])].toSorted();
}

test("knows every state that work and its steps can have", () => {
  expect(job.shape.state.options.toSorted()).toEqual(all("State"));
  expect(job.shape.kind.options.toSorted()).toEqual(all("Kind"));
  expect(job.shape.steps.element.shape.state.options.toSorted()).toEqual(all("StepState"));
});

test("knows every state of a fleet, a pool and a model, and of what is in them", () => {
  expect(fleet.shape.state.options.toSorted()).toEqual(all("FleetState", fleetSchema));
  expect(fleet.shape.work.options.toSorted()).toEqual(all("WorkKind", fleetSchema));
  expect(fleet.shape.paid.options.toSorted()).toEqual(all("How", fleetSchema));
  expect(member.shape.state.options.toSorted()).toEqual(all("MemberState", fleetSchema));
  expect(task.shape.state.options.toSorted()).toEqual(all("TaskState", fleetSchema));
  expect(pool.shape.state.options.toSorted()).toEqual(all("PoolState", poolsSchema));
  expect(model.shape.state.options.toSorted()).toEqual(all("ModelState", modelSchema));
  expect(serverUse.shape.stands.shape.is.options.toSorted()).toEqual(all("Is", usageSchema));
});

test("knows every state of an account, every owner of a thing and every processor", () => {
  expect(checked.shape.state.options.toSorted()).toEqual(all("State", accountsSchema));
  expect(held.shape.whose.options.toSorted()).toEqual(all("Whose", everythingSchema));
  expect(held.shape.kind.options.toSorted()).toEqual(all("Kind", everythingSchema));
  expect(comparison.shape.state.options.toSorted()).toEqual(all("State", billSchema));
  expect(credit.shape.source.options.toSorted()).toEqual(all("Source", creditsSchema));
  expect(specs.shape.arch.def.in.def.innerType.def.innerType.options.toSorted()).toEqual(all("Arch", offersSchema));
});
