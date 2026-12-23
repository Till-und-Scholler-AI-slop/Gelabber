import { useInterfacePreferences, type Density } from "./preferences.ts";

export type ListSizes = {
  railGap: number;
  row: number;
  rowGap: number;
  person: number;
  member: number;
  groupGap: number;
};

/** The tokens of index.css (`html[data-density]`) that the virtual lists place
 * their rows by, in px. density.browser.test.tsx holds the two together. */
export const LIST_SIZES: Record<Density, ListSizes> = {
  compact: {
    railGap: 12,
    row: 30,
    rowGap: 0,
    person: 24,
    member: 38,
    groupGap: 12,
  },
  comfortable: {
    railGap: 16,
    row: 34,
    rowGap: 2,
    person: 28,
    member: 42,
    groupGap: 16,
  },
  spacious: {
    railGap: 20,
    row: 38,
    rowGap: 4,
    person: 32,
    member: 46,
    groupGap: 20,
  },
};

export function useListSizes(): ListSizes {
  return LIST_SIZES[useInterfacePreferences((s) => s.density)];
}
