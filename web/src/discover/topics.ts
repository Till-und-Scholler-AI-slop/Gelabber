// The topics of a listing (GEL-168), in the order of the backend's fixed
// list (`directory/topics.rs`). The API sends the keys; the names are ours.

import { translate } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";

export const TOPICS = [
  "gaming",
  "music",
  "art",
  "tech",
  "study",
  "community",
  "other",
] as const;

export type Topic = (typeof TOPICS)[number];

export const isTopic = (value: unknown): value is Topic =>
  TOPICS.some((topic) => topic === value);

/** "Musik" for `music`; the key itself for one a newer server knows. */
export const topicName = (key: string): string =>
  isTopic(key) ? translate(discovery, `topic.${key}`) : key;
