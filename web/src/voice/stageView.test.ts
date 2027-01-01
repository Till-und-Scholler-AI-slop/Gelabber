import { describe, expect, it } from "vitest";

import {
  choicesFor,
  chooseBoard,
  chooseEven,
  chooseRoom,
  pinPicture,
  useStageChoices,
} from "./stageView.ts";
import { IDLE_VOICE, useVoice } from "./voiceStore.ts";

const call = "a/stage";
const choices = () => choicesFor(useStageChoices.getState(), call);

describe("stage view", () => {
  it("brings a pinned picture to the front, in place of the board and the same size for all", () => {
    chooseEven(call, true);
    pinPicture(call, "mia-v");
    expect(choices()).toMatchObject({ even: false, pinned: "mia-v" });
    chooseBoard(call, true);
    pinPicture(call, "mia-v");
    expect(choices()).toMatchObject({ board: false, pinned: "mia-v" });
    // Another call has none of these.
    expect(choicesFor(useStageChoices.getState(), "a/other")).toMatchObject({
      board: false,
      pinned: null,
    });
  });

  it("lets go of the pinned picture and the board for the same size", () => {
    pinPicture(call, "mia-v");
    chooseEven(call, true);
    expect(choices()).toMatchObject({ even: true, pinned: null });
    chooseBoard(call, true);
    expect(choices()).toMatchObject({ even: false, board: true });
    chooseEven(call, true);
    expect(choices()).toMatchObject({ even: true, board: false });
  });

  it("comes back to the pinned picture when the board closes", () => {
    pinPicture(call, "mia-v");
    chooseBoard(call, true);
    chooseBoard(call, false);
    expect(choices()).toMatchObject({ board: false, pinned: "mia-v" });
  });

  it("keeps the room for after the pictures", () => {
    chooseRoom(call, true);
    pinPicture(call, "mia-v");
    expect(choices().room).toBe(true);
    pinPicture(call, null);
    expect(choices()).toMatchObject({ room: true, pinned: null });
  });

  it("forgets the choices when the call ends", () => {
    useVoice.setState({
      ...IDLE_VOICE,
      status: "joined",
      serverId: "a",
      channelId: "stage",
    });
    pinPicture(call, "kim-s");
    chooseRoom(call, true);
    useVoice.setState({ ...IDLE_VOICE });
    expect(choices()).toMatchObject({ room: false, pinned: null });
  });
});
