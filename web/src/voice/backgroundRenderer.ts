// Replaces what is behind the person in a camera picture (GEL-184), in the
// background worker: WebGL shrinks the picture for the segmentation module,
// blurs or draws the background and puts the person in front. The module is
// desktop/background, which the desktop app runs natively.
import { BACKDROPS, type BackgroundEffect } from "./backgroundMessages.ts";

type Exports = {
  memory: WebAssembly.Memory;
  create: () => number;
  side: () => number;
  pixels: (state: number) => number;
  run: (state: number) => number;
  backdrop: (
    state: number,
    index: number,
    width: number,
    height: number,
  ) => number;
};

/** The shorter side of the small picture the blur works on, as in the
 * desktop app (picture.rs). */
const BLUR_SIDE = 90;
/** A backdrop is a soft gradient: drawn small, enlarged by the GPU. */
const BACKDROP_SIDE = 180;

// Textures keep the picture's first row at v = 0; only the canvas, whose
// first row is at the top, needs it turned.
const VERTEX = `#version 300 es
layout(location = 0) in vec2 corner;
uniform bool turn;
out vec2 at;
void main() {
  at = turn ? vec2(corner.x, 1.0 - corner.y) : corner;
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}`;
const HEADER = `#version 300 es
precision highp float;
in vec2 at;
out vec4 colour;
`;
const COPY = `${HEADER}
uniform sampler2D picture;
void main() { colour = texture(picture, at); }`;
// The person counts as little as possible, or their colours would shine
// around them.
const WEIGH = `${HEADER}
uniform sampler2D picture;
uniform sampler2D mask;
void main() {
  float share = 1.0 - texture(mask, at).r * 254.0 / 255.0;
  colour = vec4(texture(picture, at).rgb * share, share);
}`;
const BLUR = `${HEADER}
uniform sampler2D picture;
uniform vec2 along;
void main() {
  vec4 sum = vec4(0.0);
  float shares = 0.0;
  for (int i = -16; i <= 16; i++) {
    float share = exp(float(-i * i) / (2.0 * 5.5 * 5.5));
    sum += texture(picture, at + along * float(i)) * share;
    shares += share;
  }
  colour = sum / shares;
}`;
const COMPOSE = `${HEADER}
uniform sampler2D picture;
uniform sampler2D mask;
uniform sampler2D behind;
void main() {
  vec4 back = texture(behind, at);
  vec3 person = textureLod(picture, at, 0.0).rgb;
  float share = texture(mask, at).r;
  colour = vec4(mix(back.rgb / max(back.a, 1.0 / 255.0), person, share), 1.0);
}`;

type Target = {
  texture: WebGLTexture;
  frame: WebGLFramebuffer;
  width: number;
  height: number;
};

export class BackgroundRenderer {
  readonly canvas = new OffscreenCanvas(1, 1);
  private readonly gl: WebGL2RenderingContext;
  private readonly wasm: Exports;
  private readonly state: number;
  private readonly side: number;
  private readonly copy: WebGLProgram;
  private readonly weigh: WebGLProgram;
  private readonly blur: WebGLProgram;
  private readonly compose: WebGLProgram;
  private readonly picture: WebGLTexture;
  private readonly mask: WebGLTexture;
  private readonly look: Target;
  private behind: [Target, Target] | null = null;

  constructor(
    module: WebAssembly.Module,
    private readonly effect: BackgroundEffect,
  ) {
    const gl = this.canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
    });
    if (!gl) throw new Error("no WebGL 2");
    this.gl = gl;
    this.wasm = new WebAssembly.Instance(module, {})
      .exports as unknown as Exports;
    this.state = this.wasm.create();
    if (!this.state) throw new Error("the model did not build");
    this.side = this.wasm.side();
    // One triangle over the whole target.
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([0, 0, 2, 0, 0, 2]),
      gl.STATIC_DRAW,
    );
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    this.copy = this.program(COPY);
    this.weigh = this.program(WEIGH);
    this.blur = this.program(BLUR);
    this.compose = this.program(COMPOSE);
    this.picture = this.texture(gl.LINEAR_MIPMAP_LINEAR);
    this.look = this.target(this.side, this.side);
    this.mask = this.texture();
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R8, this.side, this.side);
  }

  /** Draws `picture` with its background replaced to `canvas`. Throws when
   * it cannot; the canvas then never holds the picture as it came. */
  draw(picture: VideoFrame | ImageBitmap, width: number, height: number): void {
    const { gl } = this;
    if (this.canvas.width !== width || this.canvas.height !== height) {
      this.canvas.width = width;
      this.canvas.height = height;
      this.resize(width, height);
    }
    gl.bindTexture(gl.TEXTURE_2D, this.picture);
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      gl.RGBA8,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      picture,
    );
    gl.generateMipmap(gl.TEXTURE_2D);
    this.pass(this.copy, this.look, { picture: this.picture });
    this.segment();
    const [first, second] = this.behind!;
    if (this.effect === "blur") {
      const mask = this.mask;
      this.pass(this.weigh, first, { picture: this.picture, mask });
      this.pass(this.blur, second, { picture: first.texture }, [
        1 / first.width,
        0,
      ]);
      this.pass(this.blur, first, { picture: second.texture }, [
        0,
        1 / first.height,
      ]);
    }
    this.pass(this.compose, null, {
      picture: this.picture,
      mask: this.mask,
      behind: first.texture,
    });
    if (gl.isContextLost()) throw new Error("the WebGL context was lost");
    const error = gl.getError();
    if (error !== gl.NO_ERROR) throw new Error(`WebGL error ${error}`);
  }

  /** The module's memory, anew each time: growing it detaches old views. */
  private bytes(pointer: number, length: number): Uint8Array {
    return new Uint8Array(this.wasm.memory.buffer, pointer, length);
  }

  private segment(): void {
    const { gl, side, wasm, state } = this;
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.look.frame);
    const pixels = this.bytes(wasm.pixels(state), side * side * 4);
    gl.readPixels(0, 0, side, side, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    const mask = this.bytes(wasm.run(state), side * side);
    gl.bindTexture(gl.TEXTURE_2D, this.mask);
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      0,
      0,
      0,
      side,
      side,
      gl.RED,
      gl.UNSIGNED_BYTE,
      mask,
    );
  }

  private resize(width: number, height: number): void {
    const { gl } = this;
    for (const { texture, frame } of this.behind ?? []) {
      gl.deleteTexture(texture);
      gl.deleteFramebuffer(frame);
    }
    const side = this.effect === "blur" ? BLUR_SIDE : BACKDROP_SIDE;
    const scale = Math.min(1, side / Math.min(width, height));
    const small = [width, height].map((size) =>
      Math.max(1, Math.round(size * scale)),
    ) as [number, number];
    this.behind = [this.target(...small), this.target(...small)];
    if (this.effect === "blur") return;
    const index = BACKDROPS.indexOf(this.effect);
    const pointer = this.wasm.backdrop(this.state, index, ...small);
    if (!pointer) throw new Error(`no background ${this.effect}`);
    gl.bindTexture(gl.TEXTURE_2D, this.behind[0].texture);
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      0,
      0,
      0,
      ...small,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      this.bytes(pointer, small[0] * small[1] * 4),
    );
  }

  /** Runs `program` over `target`, or over the canvas. */
  private pass(
    program: WebGLProgram,
    target: Target | null,
    textures: Record<string, WebGLTexture>,
    along?: [number, number],
  ): void {
    const { gl } = this;
    gl.useProgram(program);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target?.frame ?? null);
    const { width, height } = target ?? this.canvas;
    gl.viewport(0, 0, width, height);
    Object.entries(textures).forEach(([name, texture], unit) => {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform1i(gl.getUniformLocation(program, name), unit);
    });
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(gl.getUniformLocation(program, "turn"), target ? 0 : 1);
    if (along) gl.uniform2f(gl.getUniformLocation(program, "along"), ...along);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  private texture(minify: number = this.gl.LINEAR): WebGLTexture {
    const { gl } = this;
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, minify);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return texture;
  }

  private target(width: number, height: number): Target {
    const { gl } = this;
    const texture = this.texture();
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, width, height);
    const frame = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame);
    gl.framebufferTexture2D(
      gl.FRAMEBUFFER,
      gl.COLOR_ATTACHMENT0,
      gl.TEXTURE_2D,
      texture,
      0,
    );
    return { texture, frame, width, height };
  }

  private program(fragment: string): WebGLProgram {
    const { gl } = this;
    const program = gl.createProgram();
    for (const [type, source] of [
      [gl.VERTEX_SHADER, VERTEX],
      [gl.FRAGMENT_SHADER, fragment],
    ] as const) {
      const shader = gl.createShader(type)!;
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS))
      throw new Error(`a shader failed: ${gl.getProgramInfoLog(program)}`);
    return program;
  }
}
