import { Gateway, type SocketLike } from "./client.ts";

type Handler = (event: { data?: string }) => void;

/** For tests: a socket without a network. `sent` holds what the client sent,
 * `emit` and `frame` are the server's side. */
export class TestSocket implements SocketLike {
  sent: string[] = [];
  private readonly listeners = new Map<string, Set<Handler>>();
  send(data: string) {
    this.sent.push(data);
  }
  close() {
    this.emit("close");
  }
  addEventListener(type: string, handler: Handler) {
    const known = this.listeners.get(type) ?? new Set();
    this.listeners.set(type, known.add(handler));
  }
  removeEventListener(type: string, handler: Handler) {
    this.listeners.get(type)?.delete(handler);
  }
  emit(type: string, data?: string) {
    for (const handler of this.listeners.get(type) ?? []) handler({ data });
  }
  frame(data: unknown) {
    this.emit("message", JSON.stringify(data));
  }
}

/** A gateway, not started, and the sockets it opens. */
export function fakeGateway() {
  const sockets: TestSocket[] = [];
  const gateway = new Gateway({
    open: () => {
      const socket = new TestSocket();
      sockets.push(socket);
      return socket;
    },
  });
  return { gateway, sockets };
}
