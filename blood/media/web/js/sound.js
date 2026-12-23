// The sound devices of a page. Everything that was opened is closed on every path, in this order:
// silence the worklets and wait until they have left, stop the devices, then drop the context.
const ANSWERS_WITHIN = 3000;

const within = (promise, ms = ANSWERS_WITHIN) => {
  let timer;
  return Promise.race([promise, new Promise((_, no) => { timer = setTimeout(() => no(new Error(`the sound system did not answer within ${ms} ms`)), ms); })]).finally(() => clearTimeout(timer));
};

export class Sound {
  // `give(name, port)` hands a port to the engine's thread. `onLost` is called once when a device goes away.
  constructor(give, onLost) { Object.assign(this, { give, onLost, context: null, ends: [], streams: [], closed: false }); }

  // Opens loudspeaker and microphone. Without a microphone people can still listen: `heard` says why.
  async open({ constraints, speaker }) {
    try {
      const context = (this.context = new AudioContext({ sampleRate: 48000, latencyHint: "interactive" }));
      if (speaker && context.setSinkId) await within(context.setSinkId(speaker));
      await within(context.audioWorklet.addModule(new URL("./sound-worklet.js", import.meta.url)));
      this.check();
      const play = this.end("play", "Speaker", { numberOfInputs: 0, outputChannelCount: [2] });
      play.connect(context.destination);
      // Waits for a click where the browser wants one; the call goes on meanwhile.
      context.resume().catch(() => {});
    } catch (e) {
      await this.close();
      throw e;
    }
    if (!constraints) return { heard: null };
    try {
      // No deadline: the browser is asking the person.
      const stream = await navigator.mediaDevices.getUserMedia(constraints);
      this.streams.push(stream);
      this.check();
      const [track] = stream.getAudioTracks();
      this.record(stream, "Microphone", track.getSettings?.().channelCount === 2 ? 2 : 1);
      track.onended = () => { if (!this.closed) this.onLost("the microphone went away"); };
      return { heard: null };
    } catch (e) {
      if (this.closed) await this.close();
      return { heard: `${e.name}: ${e.message}` };
    }
  }

  // The sound of a shown screen joins the running context.
  live(stream) { if (this.context && !this.closed && stream.getAudioTracks().length) this.record(stream, "LiveSound", 2); }

  record(stream, name, channels) {
    const node = this.end("record", name, { numberOfOutputs: 0, processorOptions: { channels } });
    this.context.createMediaStreamSource(stream).connect(node);
  }

  end(processor, name, options) {
    const node = new AudioWorkletNode(this.context, processor, options);
    const { port1, port2 } = new MessageChannel();
    node.port.postMessage({ port: port1 }, [port1]);
    this.give(name, port2);
    this.ends.push(node);
    return node;
  }

  // From the engine to the ear, in microseconds: what waits in the worklet and in the system.
  delay() { return this.context ? Math.round(((this.context.baseLatency ?? 0) + (this.context.outputLatency ?? 0)) * 1e6) + 30_000 : 0; }

  check() { if (this.closed) throw new Error("closed while opening"); }

  async close() {
    this.closed = true;
    const { context, ends, streams } = this;
    Object.assign(this, { context: null, ends: [], streams: [] });
    for (const node of ends) {
      const ended = new Promise((r) => { node.port.onmessage = r; });
      node.port.postMessage({ end: true });
      // A suspended context runs no worklet, and then there is nothing to wait for either.
      await within(ended, context.state === "running" ? 500 : 50).catch(() => {});
      node.disconnect();
    }
    for (const s of streams) for (const t of s.getTracks()) { t.onended = null; t.stop(); }
    if (context && context.state !== "closed") await within(context.close()).catch(() => {});
  }
}
