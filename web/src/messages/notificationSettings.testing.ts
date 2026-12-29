import type { NotificationSetting } from "./notificationSettings.ts";

/** For tests: a stored setting that changes nothing but `change`. */
export const fakeSetting = (
  scope: NotificationSetting["scope"],
  id: string,
  change: Partial<NotificationSetting>,
): NotificationSetting => ({
  scope,
  id,
  level: null,
  muted: false,
  muted_until: null,
  voice: false,
  live: null,
  suppress_everyone: false,
  ...change,
});
