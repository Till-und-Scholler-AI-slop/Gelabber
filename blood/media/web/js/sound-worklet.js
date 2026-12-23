// The two ends of the sound on the audio thread: samples travel to and from the engine's thread in
// blocks of 10 ms, through a port that arrives as the first message.
const BLOCK = 480;

class End extends AudioWorkletProcessor {
  constructor() {
    super();
    this.on = true;
    this.engine = null;
    this.port.onmessage = ({ data }) => {
      if (data.port) { this.engine = data.port; this.begin(); }
      if (data.end) { this.on = false; this.engine?.close(); this.engine = null; this.port.postMessage("ended"); }
    };
  }
  begin() {}
}

registerProcessor("record", class extends End {
  constructor(options) {
    super();
    this.channels = options.processorOptions.channels;
    this.block = new Float32Array(BLOCK * this.channels);
    this.at = 0;
  }
  process([input]) {
    if (!this.on) return false;
    if (!this.engine || !input.length) return true;
    for (let i = 0; i < input[0].length; i++) {
      for (let c = 0; c < this.channels; c++) this.block[this.at++] = (input[c] ?? input[0])[i];
      if (this.at < this.block.length) continue;
      this.engine.postMessage(this.block, [this.block.buffer]);
      this.block = new Float32Array(BLOCK * this.channels);
      this.at = 0;
    }
    return true;
  }
});

// Blocks that wait here or are asked for. Three survive a pause of 20 ms on the engine's thread.
const LEAD = 3;

registerProcessor("play", class extends End {
  constructor() { super(); this.blocks = []; this.at = 0; this.asked = 0; this.missing = 0; }
  begin() {
    this.engine.onmessage = ({ data }) => { this.asked--; this.blocks.push(data); };
    this.ask();
  }
  ask() {
    const more = LEAD - this.blocks.length - this.asked;
    if (more > 0) { this.asked += more; this.engine.postMessage(more); }
  }
  process(inputs, [output]) {
    if (!this.on) return false;
    if (!this.engine) return true;
    const [left, right] = output;
    for (let i = 0; i < left.length; i++) {
      const block = this.blocks[0];
      if (!block) { this.missing++; continue; }
      left[i] = block[this.at++];
      if (right) right[i] = block[this.at]; else left[i] = (left[i] + block[this.at]) / 2;
      this.at++;
      if (this.at === block.length) { this.blocks.shift(); this.at = 0; }
    }
    this.ask();
    return true;
  }
});
