// The numbers and sources on the landing page. Each was measured or looked
// up; the notes at the page's end (Notes.tsx) say where and when. Change a
// number only together with its note.

/** Memory in MB: the whole v0.19.0 server without visitors, the same one
 * with eight people in a video call, and the desktop app in a voice channel
 * (its recorded load test, GEL-11). */
export const MEMORY = { server: 261, call: 600, app: 175 } as const;

/** What one square of the memory picture stands for, in MB. Its 1024
 * squares are 8 GB. */
export const SQUARE_MB = 8;
export const TOTAL_MB = 1024 * SQUARE_MB;

/** What `docker stats` said of the server without visitors. */
export const DOCKER_STATS = [
  ["api", "9.305MiB"],
  ["coturn", "8.598MiB"],
  ["media", "13.52MiB"],
  ["minio", "137.1MiB"],
  ["postgres", "62.6MiB"],
  ["proxy", "10.82MiB"],
  ["redis", "7.219MiB"],
  ["web", "11.74MiB"],
] as const;

export const SOURCES = {
  streaming:
    "https://support.discord.com/hc/en-us/articles/360040816151-Go-Live-and-Screen-Share",
  files:
    "https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ",
  themes:
    "https://support.discord.com/hc/en-us/articles/115000435108-What-are-Nitro-Nitro-Basic",
} as const;

export const HOSTED_SIGN_UP = "https://gelabber.com/register";
