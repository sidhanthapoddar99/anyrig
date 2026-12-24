import { z } from "zod";
import { get } from "./client";

const version = z.object({
  name: z.string(),
  version: z.string(),
  schema_min: z.number(),
  schema_max: z.number(),
});

export const getVersion = (signal?: AbortSignal) => get("/api/version", version, signal);
