import { describe, expect, it } from "vitest";

import { followLaunches, type LaunchParams } from "./launch.ts";

/** A browser's launch queue that hands over `launches` once a consumer is set. */
function browser(launches: LaunchParams[]) {
  const opened: string[] = [];
  const target = {
    location: { origin: "https://chat.example.org" },
    launchQueue: {
      setConsumer(consumer: (params: LaunchParams) => void) {
        for (const launch of launches) consumer(launch);
      },
    },
  };
  return { target, opened, navigate: (href: string) => opened.push(href) };
}

describe("launches of the installed app", () => {
  it("open the link's path in the running window", () => {
    const { target, opened, navigate } = browser([
      { targetURL: "https://chat.example.org/invite/k7xm2pqrstuv" },
      { targetURL: "https://chat.example.org/s/a/c/b?m=c#chat" },
      // Started from its icon: no link.
      {},
    ]);
    expect(followLaunches(target, navigate)).toBe(true);
    expect(opened).toEqual(["/invite/k7xm2pqrstuv", "/s/a/c/b?m=c#chat"]);
  });

  it("ignore another origin", () => {
    const { target, opened, navigate } = browser([
      { targetURL: "https://other.example.org/invite/x" },
    ]);
    followLaunches(target, navigate);
    expect(opened).toEqual([]);
  });

  it("leave browsers without a launch queue alone", () => {
    expect(
      followLaunches({ location: { origin: "https://x.test" } }, () => {}),
    ).toBe(false);
  });
});
