// The pages that work, by their address in the menu. A test holds this list to the menu's own.
import type { ComponentType } from "react";
import type { PageProps } from "@/lib/page-props";
import { BackgroundJobs } from "@/modules/background-jobs";
import { Bill } from "@/modules/bill";
import { Choose } from "@/modules/choose";
import { CloudAccounts } from "@/modules/cloud-accounts";
import { CopiesPage } from "@/modules/copies";
import { Cost } from "@/modules/cost";
import { CreditsPage } from "@/modules/credits";
import { Fleets } from "@/modules/fleets";
import { Groups } from "@/modules/groups";
import { Help } from "@/modules/help";
import { InForce } from "@/modules/in-force";
import { Limits } from "@/modules/limits";
import { Models } from "@/modules/models";
import { OnTheAccounts } from "@/modules/on-the-accounts";
import { Overview } from "@/modules/overview";
import { OwnServers } from "@/modules/own-servers";
import { Pools } from "@/modules/pools";
import { PriceHistory } from "@/modules/prices";
import { Problems } from "@/modules/problems";
import { ProjectFile } from "@/modules/project-file";
import { Quotas } from "@/modules/quotas";
import { RegionsPage } from "@/modules/regions";
import { Reserved } from "@/modules/reserved";
import { Reports } from "@/modules/reports";
import { Commands } from "@/modules/runs";
import { PastServersPage, RunningServers } from "@/modules/servers";
import { Service } from "@/modules/service";
import { CapSettings, GeneralSettings } from "@/modules/settings";
import { Start } from "@/modules/start";
import { StillBilling } from "@/modules/still-billing";
import { Buckets, MachineImages, Snapshots } from "@/modules/storage";
import { Registries } from "@/modules/storage/registries";
import { ThisComputer } from "@/modules/this-computer";
import { Types } from "@/modules/types";
import { Use } from "@/modules/use";

export const READY: Record<string, ComponentType<PageProps>> = {
  "overview/now": Overview,
  "servers/running": RunningServers,
  "servers/past": PastServersPage,
  "servers/start": Start,
  "servers/all": OnTheAccounts,
  "servers/groups": Groups,
  "servers/use": Use,
  "servers/fleets": Fleets,
  "servers/pools": Pools,
  "servers/models": Models,
  "runs/commands": Commands,
  "runs/copies": CopiesPage,
  "storage/buckets": Buckets,
  "storage/snapshots": Snapshots,
  "storage/images": MachineImages,
  "storage/registries": Registries,
  "runs/jobs": BackgroundJobs,
  "spending/cost": Cost,
  "spending/limits": Limits,
  "spending/still-billing": StillBilling,
  "spending/bill": Bill,
  "spending/credits": CreditsPage,
  "spending/reports": Reports,
  "catalog/types": Types,
  "catalog/quotas": Quotas,
  "catalog/reserved": Reserved,
  "catalog/regions": RegionsPage,
  "catalog/prices": PriceHistory,
  "catalog/choose": Choose,
  "accounts/cloud": CloudAccounts,
  "accounts/own-servers": OwnServers,
  "nodes/this-computer": ThisComputer,
  "settings/general": GeneralSettings,
  "settings/limits": CapSettings,
  "settings/in-force": InForce,
  "settings/project": ProjectFile,
  "health/problems": Problems,
  "health/service": Service,
  "help/help": Help,
};
