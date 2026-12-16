// The numbers and sources on the landing page. Each was measured or looked
// up; the notes at the page's end (Notes.tsx) say where and when. Change a
// number only together with its note.

/** Memory in MB that Gelabber itself takes: v0.19.0's eight containers on a
 * Debian server without visitors, the same with eight people in a video
 * call, and the desktop app in a voice channel (its recorded load test,
 * GEL-11). */
export const MEMORY = { idle: 216, call: 502, app: 175 } as const;

/** What one square of the memory picture stands for, in MB. Its 1024
 * squares are 8 GB. */
export const SQUARE_MB = 8;

/** What `docker stats` said of that server without visitors. */
export const DOCKER_STATS = [
  ["proxy", "13.64MiB"],
  ["api", "8.859MiB"],
  ["media", "7.605MiB"],
  ["coturn", "5.676MiB"],
  ["postgres", "62.48MiB"],
  ["minio", "102.4MiB"],
  ["web", "4.812MiB"],
  ["redis", "10.96MiB"],
] as const;

export const SOURCES = {
  streaming:
    "https://support.discord.com/hc/en-us/articles/360040816151-Go-Live-and-Screen-Share",
  files:
    "https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ",
  themes:
    "https://support.discord.com/hc/en-us/articles/115000435108-What-are-Nitro-Nitro-Basic",
} as const;

/** The server we run, open to everyone. */
export const HOSTED = {
  signUp: "https://gelabber.com/register",
  signIn: "https://gelabber.com/login",
} as const;
