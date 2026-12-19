/** For browser tests only: a microphone that hears a steady tone. Real
 *  sound in a real stream, so `MediaRecorder` writes a real file. */
export function toneMicrophone(): MediaStream {
  const context = new AudioContext();
  const tone = context.createOscillator();
  const ear = context.createMediaStreamDestination();
  tone.connect(ear);
  tone.start();
  return ear.stream;
}
