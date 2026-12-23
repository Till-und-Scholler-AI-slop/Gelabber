/** For tests only: a PNG of random dots, which no encoder makes small, as a
 *  photo. */
export async function noisePicture(
  width: number,
  height: number,
  { name = "foto.png", alpha = 255 } = {},
): Promise<File> {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d")!;
  const dots = new Uint32Array(width * height);
  let state = 1;
  for (let at = 0; at < dots.length; at += 1) {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) | 0;
    dots[at] = (alpha << 24) | (state >>> 8);
  }
  const data = new Uint8ClampedArray(dots.buffer);
  context.putImageData(new ImageData(data, width, height), 0, 0);
  return new File([await canvas.convertToBlob()], name, { type: "image/png" });
}
