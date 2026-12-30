import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let kept: Map<string, string>;
beforeEach(() => {
  vi.resetModules();
  kept = new Map();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => kept.set(key, value),
    removeItem: (key: string) => kept.delete(key),
  });
  vi.stubGlobal(
    "IdleDetector",
    class {
      static requestPermission = async () => "granted";
    },
  );
});
afterEach(() => vi.unstubAllGlobals());

/** Loads a module as a new page does, and says what it goes by. `change`
 * makes the choice that `kept` stands for. */
type Page = { shows: () => unknown; change: () => unknown };
const CHOICES: Array<
  [
    name: string,
    kept: Record<string, string>,
    open: () => Promise<Page>,
    before: unknown,
    after: unknown,
  ]
> = [
  [
    "the sidebar's widths and fold",
    {
      "gelabber.sidebar.width": "300",
      "gelabber.members.width": "310",
      "gelabber.sidebar.collapsed": "1",
    },
    async () => {
      const page = await import("../components/sidebarLayout.ts");
      return {
        shows: () => {
          const { sidebar, members, collapsed } = page.sidebarLayout();
          return [sidebar, members, collapsed];
        },
        change: () => {
          page.setSidebarWidth("channels", 300);
          page.setSidebarWidth("members", 310);
          page.setChannelListCollapsed(true);
        },
      };
    },
    [null, null, false],
    [300, 310, true],
  ],
  [
    "the member list, apart for pictures, and the profile column",
    {
      "gelabber.members.hidden": "1",
      "gelabber.members.hiddenWithVideo": "0",
      "gelabber.dms.profileOpen": "1",
    },
    async () => {
      const page = await import("../components/memberPanelState.ts");
      const hidden = (video: boolean) => {
        page.setMemberPanelVideo(video);
        return page.memberPanelHidden();
      };
      const profileOpen = () => {
        let open = false;
        const Probe = () => {
          open = page.useDmProfileOpen();
          return null;
        };
        renderToStaticMarkup(createElement(Probe));
        return open;
      };
      const loadedOpen = profileOpen();
      return {
        shows: () => [hidden(false), hidden(true), loadedOpen],
        change: () => {
          hidden(false);
          page.setMemberPanelHidden(true);
          hidden(true);
          page.setMemberPanelHidden(false);
          page.toggleDmProfile();
        },
      };
    },
    [false, true, false],
    [true, false, true],
  ],
  [
    "the order of forum posts",
    { "gelabber.forum.sort": "newest" },
    async () => {
      const page = await import("../forums/sort.ts");
      return {
        shows: () => page.usePostSort.getState(),
        change: () => page.rememberPostSort("newest"),
      };
    },
    "activity",
    "newest",
  ],
  [
    "a search of one conversation",
    { "gelabber.search.conversationOnly": "1" },
    async () => {
      const page = await import("../messages/searchScope.ts");
      return {
        shows: () => page.useSearchesWide.getState(),
        change: () => page.rememberSearchesWide(false),
      };
    },
    true,
    false,
  ],
  [
    "going away with the computer",
    { "gelabber.presence.systemIdle": "1" },
    async () => {
      const page = await import("../presence/systemIdle.ts");
      return {
        shows: () => page.useSystemIdle.getState().enabled,
        change: page.enableSystemIdle,
      };
    },
    false,
    true,
  ],
  [
    "this device's own theme",
    { "gelabber.themes.device": "light" },
    async () => {
      const page = await import("../theme/device.ts");
      return {
        shows: () => page.useDeviceTheme.getState().id,
        change: () => page.setDeviceTheme("light"),
      };
    },
    null,
    "light",
  ],
  [
    "keeping conversations on this device",
    { "gelabber.saveConversations": "on" },
    async () => {
      const page = await import("../saved/preference.ts");
      return {
        shows: () => page.useSavingChoice.getState().choice,
        change: () => page.chooseSaving(true),
      };
    },
    null,
    "on",
  ],
  [
    "the floating Live's place and width",
    {
      "gelabber.liveFloat.corner": "bottom-left",
      "gelabber.liveFloat.width": "420",
    },
    async () => {
      const page = await import("../voice/floatingLive.ts");
      return {
        shows: () => {
          const { corner, width } = page.useFloatingLive.getState();
          return [corner, width];
        },
        change: () => {
          page.moveFloatingLive("bottom-left");
          page.resizeFloatingLive(420);
        },
      };
    },
    ["top-right", null],
    ["bottom-left", 420],
  ],
  [
    "closing the chat of conversation calls",
    { "gelabber.voiceChat.closedInCalls": "1" },
    async () => {
      const page = await import("../components/voiceChatState.ts");
      return {
        shows: () => page.useVoiceChatState.getState().openInCalls,
        change: () => page.setVoiceChatShown("dm-1", "column", false, true),
      };
    },
    true,
    false,
  ],
];

describe("what this browser keeps", () => {
  it.each(CHOICES)(
    "remembers %s for the next page",
    async (_name, stored, open, before, after) => {
      const page = await open();
      expect(page.shows()).toEqual(before);
      await page.change();
      expect(Object.fromEntries(kept)).toEqual(stored);
      vi.resetModules();
      expect((await open()).shows()).toEqual(after);
    },
  );

  it.each(CHOICES)(
    "goes on without storage: %s",
    async (_name, _stored, open, before) => {
      const blocked = () => {
        throw new DOMException("blocked", "SecurityError");
      };
      vi.stubGlobal("localStorage", {
        getItem: blocked,
        setItem: blocked,
        removeItem: blocked,
      });
      const page = await open();
      expect(page.shows()).toEqual(before);
      await page.change();
    },
  );

  it("follows a device theme that another tab chose, and forgets one", async () => {
    const page = await import("../theme/device.ts");
    kept.set("gelabber.themes.device", "light");
    page.reloadDeviceTheme();
    expect(page.useDeviceTheme.getState().id).toBe("light");
    page.setDeviceTheme(null);
    expect(kept.size).toBe(0);
  });

  it("keeps a closed contrast hint until the system asks again", async () => {
    const page = await import("../theme/contrast.ts");
    page.dismissContrastHint();
    expect(Object.fromEntries(kept)).toEqual({
      "gelabber.contrastHint.dismissed": "1",
    });
    page.dismissContrastHint(false);
    expect(kept.size).toBe(0);
  });
});
