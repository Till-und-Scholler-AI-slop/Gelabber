import { describe, expect, it } from "vitest";

import { closesSheet, swipeGesture } from "./swipeGesture.ts";

const at = (x: number, y: number, ms = 0) => ({ x, y, at: ms });

describe("a swipe to the left", () => {
  const landed = (within?: number) => {
    const gesture = swipeGesture({ towards: "left", within });
    gesture.down(at(200, 100));
    return gesture;
  };

  it("starts after 10px and then says how far it went", () => {
    const gesture = landed();
    expect(gesture.move(at(191, 100, 10))).toBeNull();
    expect(gesture.move(at(185, 104, 20))).toBe(15);
    expect(gesture.move(at(120, 110, 30))).toBe(80);
  });

  it("follows the finger back, and to the other side of its start", () => {
    const gesture = landed();
    gesture.move(at(120, 100, 10));
    expect(gesture.move(at(170, 100, 20))).toBe(30);
    expect(gesture.up(at(210, 100, 30))).toMatchObject({ travel: -10 });
  });

  it.each([
    ["down", at(195, 130, 10)],
    ["up", at(195, 70, 10)],
    ["aslant, not clearly sideways", at(180, 115, 10)],
    ["to the right", at(230, 100, 10)],
  ])(
    "is none when the finger first goes %s, whatever it does then",
    (_, first) => {
      const gesture = landed();
      expect(gesture.move(first)).toBeNull();
      expect(gesture.move(at(50, 100, 20))).toBeNull();
      expect(gesture.up(at(50, 100, 30))).toBeNull();
    },
  );

  it("stays one when the finger wanders up or down later", () => {
    const gesture = landed();
    gesture.move(at(180, 100, 10));
    expect(gesture.move(at(130, 250, 20))).toBe(70);
  });

  it("does not start once the finger rested for `within`, but may last longer", () => {
    const rested = landed(450);
    expect(rested.move(at(100, 100, 450))).toBeNull();
    const slow = landed(450);
    slow.move(at(180, 100, 449));
    expect(slow.move(at(100, 100, 2000))).toBe(100);
  });

  it("is over once cancelled", () => {
    const gesture = landed();
    gesture.move(at(120, 100, 10));
    gesture.cancel();
    expect(gesture.move(at(100, 100, 20))).toBeNull();
    expect(gesture.up(at(100, 100, 30))).toBeNull();
  });
});

describe("dragging a sheet down", () => {
  const dragged = (...points: [number, number][]) => {
    const gesture = swipeGesture({ towards: "down" });
    const [first, ...rest] = points.map(([y, ms]) => at(100, y, ms));
    gesture.down(first!);
    for (const point of rest) gesture.move(point);
    return gesture.up(rest.at(-1)!)!;
  };

  it("closes it past 120px, however slow", () => {
    expect(closesSheet(dragged([0, 0], [60, 1000], [119, 2000]), 600)).toBe(
      false,
    );
    expect(closesSheet(dragged([0, 0], [60, 1000], [120, 2000]), 600)).toBe(
      true,
    );
  });

  it("closes a low one past a third of its height", () => {
    const release = dragged([0, 0], [30, 1000], [60, 2000]);
    expect(closesSheet(release, 180)).toBe(true);
    expect(closesSheet(release, 300)).toBe(false);
  });

  it("closes it with a flick over a short way", () => {
    const release = dragged([0, 0], [15, 20], [45, 60]);
    expect(release.speed).toBeCloseTo(0.75);
    expect(closesSheet(release, 600)).toBe(true);
  });

  it("does not take a fast start for a flick once the finger rested", () => {
    const gesture = swipeGesture({ towards: "down" });
    gesture.down(at(100, 0, 0));
    gesture.move(at(100, 20, 10));
    gesture.move(at(100, 60, 30));
    const release = gesture.up(at(100, 60, 500))!;
    expect(release.speed).toBe(0);
    expect(closesSheet(release, 600)).toBe(false);
  });

  it("leaves it open when it is let go on the way back up", () => {
    const release = dragged([0, 0], [90, 200], [40, 260]);
    expect(release.speed).toBeLessThan(0);
    expect(closesSheet(release, 600)).toBe(false);
  });
});
