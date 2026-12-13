import { askForVoiceChat } from "../components/voiceChatState.ts";
import { voiceChatTarget } from "../messages/notify.ts";
import { followLaunches, type LaunchQueue } from "./launch.ts";
import { followNotificationTaps } from "./notifications.ts";
import { registerServiceWorker } from "./register.ts";

/**
 * What only the production build in a browser starts: the service worker
 * (the offline page, and on phones the notifications, which go through its
 * registration), the change of route a tap on such a notification leads
 * to, and the links the installed app is launched with (GEL-312). Vite's
 * dev server gets none of them. Answers whether it started them.
 */
export function startPwa(app: {
  user: () => string | undefined;
  navigate: (to: { href: string }) => unknown;
}): boolean {
  if (!import.meta.env.PROD) return false;
  registerServiceWorker();
  followLaunches(window as Window & { launchQueue?: LaunchQueue }, (href) => {
    void app.navigate({ href });
  });
  followNotificationTaps({
    user: app.user,
    open: (path) => {
      // A voice channel's chat (GEL-511): its page without the fragment,
      // so a tap on the page already shown adds no step to the history,
      // and the chat opens once the router has written the address. Where
      // the chat covers the stage it adds a step of its own
      // (useVoiceChat.ts).
      const chat = voiceChatTarget(path);
      if (!chat) {
        void app.navigate({ href: path });
        return;
      }
      void Promise.resolve(app.navigate({ href: chat.page })).then(() =>
        askForVoiceChat(chat.channelId),
      );
    },
  });
  return true;
}
