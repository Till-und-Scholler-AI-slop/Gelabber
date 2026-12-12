// Links that open the installed app (GEL-312). The manifest's
// `launch_handler` asks Chromium to bring a running app window to the front
// and hand it the link through `launchQueue` instead of loading the page
// again, so a running call goes on; the app then opens the link's path.

export type LaunchParams = { targetURL?: string };

export type LaunchQueue = {
  setConsumer(consumer: (params: LaunchParams) => void): void;
};

/**
 * Opens each launch's path of this origin with `navigate`. False where the
 * browser has no `launchQueue` (it then loads the link as a page).
 */
export function followLaunches(
  target: { launchQueue?: LaunchQueue; location: { origin: string } },
  navigate: (href: string) => void,
): boolean {
  const queue = target.launchQueue;
  if (!queue) return false;
  queue.setConsumer(({ targetURL }) => {
    if (!targetURL) return;
    const url = new URL(targetURL);
    if (url.origin !== target.location.origin) return;
    navigate(`${url.pathname}${url.search}${url.hash}`);
  });
  return true;
}
