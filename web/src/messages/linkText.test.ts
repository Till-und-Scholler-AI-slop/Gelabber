import { expect, it } from "vitest";

import cases from "./linkText.cases.json";
import { realAddress } from "./linkText.ts";

// The desktop app is held to the same cases
// (desktop/ui/src/screens/chat/link_text.rs).
it.each(cases)("shows for „$text“ to $href: $address", (link) => {
  expect(realAddress(link)).toBe(link.address);
});
