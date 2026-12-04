// Where a Live is announced. The client subscribes every listed server so
// the rail can mark calls and Lives on its tiles (GEL-173), and so hears the
// Lives of all of them. A notice (liveNotices.ts: the toast, the system
// notification, the cue) stays where it was before that: on the servers
// the view, the notifications and the call subscribe (`liveNoticeServers`
// in ws/useGateway.ts, which keeps this current).

let announced: ReadonlySet<string> = new Set();

export function setLiveNoticeServers(servers: readonly string[]): void {
  announced = new Set(servers);
}

/** A Live on this server raises a notice. */
export function announcesLives(serverId: string): boolean {
  return announced.has(serverId);
}
