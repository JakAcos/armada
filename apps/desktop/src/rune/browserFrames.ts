// Only the newest waiting frame is useful if decoding or drawing falls behind Chromium.
export function frameWindow(send: (frame: ArrayBuffer, sequence: number) => void) {
  let sequence = 0;
  let inFlight = false;
  let latest: ArrayBuffer | null = null;
  const push = (frame: ArrayBuffer) => {
    if (inFlight) {
      latest = frame;
      return;
    }
    inFlight = true;
    send(frame, ++sequence);
  };
  const painted = (ack: number) => {
    if (!inFlight || ack !== sequence) return;
    inFlight = false;
    const frame = latest;
    latest = null;
    if (frame !== null) push(frame);
  };
  return { push, painted };
}
