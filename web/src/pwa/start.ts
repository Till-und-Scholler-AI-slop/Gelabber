import { askForVoiceChat } from "../components/voiceChatState.ts";
import { voiceChatTarget } from "../messages/notify.ts";
import { followNotificationTaps } from "./notifications.ts";
import { registerServiceWorker } from "./register.ts";

/**
 * What only the production build in a browser starts: the service worker
 * (the offline page, and on phones the notifications, which go through its
 * registration) and the change of route a tap on such a notification leads
 * to. Vite's dev server gets neither. Answers whether it
 * started them.
 */
export function startPwa(app: {
  user: () => string | undefined;
  navigate: (to: { href: string }) => unknown;
}): boolean {
  if (!import.meta.env.PROD) return false;
  registerServiceWorker();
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
