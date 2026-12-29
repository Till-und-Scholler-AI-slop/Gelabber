const stops: (() => void)[] = [];

/** A stream as a camera or a Live sends one. Its track is there at once;
 * its moving picture comes when `start` runs, as frames reach a tile some
 * time after its stream. */
export function waitingStream(): { stream: MediaStream; start: () => void } {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 36;
  const context = canvas.getContext("2d")!;
  // 0: a frame is sent only when asked for.
  const stream = canvas.captureStream(0);
  const [track] = stream.getVideoTracks() as CanvasCaptureMediaStreamTrack[];
  let frame = 0;
  let next = 0;
  const draw = () => {
    frame += 1;
    context.fillStyle = frame % 2 ? "#246" : "#642";
    context.fillRect(0, 0, canvas.width, canvas.height);
    track?.requestFrame();
    next = requestAnimationFrame(draw);
  };
  stops.push(() => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((each) => each.stop());
  });
  return { stream, start: draw };
}

/** A stream whose picture plays already. */
export function pictureStream(): MediaStream {
  const { stream, start } = waitingStream();
  start();
  return stream;
}

/** Ends every stream made here; for `afterEach`. */
export function stopPictures(): void {
  for (const stop of stops.splice(0)) stop();
}
