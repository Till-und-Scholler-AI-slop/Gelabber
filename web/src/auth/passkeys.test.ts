import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  createPasskey,
  getPasskey,
  passkeysSupported,
  PasskeyPromptError,
  type CreationOptionsJSON,
  type RequestOptionsJSON,
} from "./passkeys.ts";

// GEL-262: the browser's WebAuthn prompt takes binary options and answers
// binary results; webauthn-rs sends and reads them as base64url without
// padding.

const bytes = (...values: number[]) => new Uint8Array(values).buffer;
const seen = (buffer: unknown) =>
  Array.from(new Uint8Array(buffer as ArrayBuffer));

const credentials = { create: vi.fn(), get: vi.fn() };

beforeEach(() => {
  vi.stubGlobal("PublicKeyCredential", class {});
  vi.stubGlobal("navigator", { credentials });
});
afterEach(() => {
  vi.unstubAllGlobals();
  credentials.create.mockReset();
  credentials.get.mockReset();
});

const CREATION: CreationOptionsJSON = {
  publicKey: {
    rp: { id: "gelabber.example", name: "Gelabber" },
    // 0xfb 0xff: "+/" in plain base64, so the alphabet is checked too.
    user: { id: "-_8", name: "lena", displayName: "Lena" },
    challenge: "AQID",
    pubKeyCredParams: [{ type: "public-key", alg: -7 }],
    excludeCredentials: [
      { type: "public-key", id: "BAU", transports: ["usb"] },
    ],
    authenticatorSelection: { residentKey: "preferred" },
  },
};

const REQUEST: RequestOptionsJSON = {
  publicKey: {
    challenge: "AQID",
    rpId: "gelabber.example",
    allowCredentials: [{ type: "public-key", id: "BAU" }],
    userVerification: "required",
  },
};

const attestation = {
  id: "-_8",
  rawId: bytes(0xfb, 0xff),
  type: "public-key",
  response: {
    attestationObject: bytes(1, 2, 3, 4),
    clientDataJSON: bytes(5),
    getTransports: () => ["internal", "hybrid"],
  },
  getClientExtensionResults: () => ({ credProps: { rk: true } }),
};

const assertion = (userHandle: ArrayBuffer | null) => ({
  id: "BAU",
  rawId: bytes(4, 5),
  type: "public-key",
  response: {
    authenticatorData: bytes(6, 7),
    clientDataJSON: bytes(8),
    signature: bytes(9, 10, 11),
    userHandle,
  },
  getClientExtensionResults: () => ({}),
});

describe("passkeysSupported", () => {
  it("needs PublicKeyCredential", () => {
    expect(passkeysSupported()).toBe(true);
    vi.stubGlobal("PublicKeyCredential", undefined);
    expect(passkeysSupported()).toBe(false);
  });

  it("needs navigator.credentials", () => {
    vi.stubGlobal("navigator", {});
    expect(passkeysSupported()).toBe(false);
  });
});

describe("createPasskey", () => {
  it("decodes the options and encodes the new credential", async () => {
    credentials.create.mockResolvedValue(attestation);
    const created = await createPasskey(CREATION);

    const { publicKey } = credentials.create.mock.calls[0]![0] as {
      publicKey: PublicKeyCredentialCreationOptions;
    };
    expect(seen(publicKey.challenge)).toEqual([1, 2, 3]);
    expect(seen(publicKey.user.id)).toEqual([0xfb, 0xff]);
    expect(publicKey.user.name).toBe("lena");
    expect(seen(publicKey.excludeCredentials![0]!.id)).toEqual([4, 5]);
    expect(publicKey.excludeCredentials![0]!.transports).toEqual(["usb"]);
    expect(publicKey.authenticatorSelection).toEqual({
      residentKey: "preferred",
    });

    expect(created).toEqual({
      id: "-_8",
      rawId: "-_8",
      type: "public-key",
      response: {
        attestationObject: "AQIDBA",
        clientDataJSON: "BQ",
        transports: ["internal", "hybrid"],
      },
      extensions: { credProps: { rk: true } },
    });
  });

  it("leaves the transports out where the browser cannot say them", async () => {
    const response = { ...attestation.response, getTransports: undefined };
    credentials.create.mockResolvedValue({ ...attestation, response });
    const created = await createPasskey(CREATION);
    expect(created.response).not.toHaveProperty("transports");
  });

  it("tells a closed prompt from a passkey the authenticator already has", async () => {
    credentials.create.mockRejectedValue(
      new DOMException("closed", "NotAllowedError"),
    );
    await expect(createPasskey(CREATION)).rejects.toEqual(
      new PasskeyPromptError("cancelled"),
    );
    credentials.create.mockRejectedValue(
      new DOMException("excluded", "InvalidStateError"),
    );
    await expect(createPasskey(CREATION)).rejects.toMatchObject({
      reason: "known",
    });
  });
});

describe("getPasskey", () => {
  it("decodes the challenge and encodes the signature", async () => {
    credentials.get.mockResolvedValue(assertion(bytes(0xfb, 0xff)));
    const signed = await getPasskey(REQUEST);

    const { publicKey } = credentials.get.mock.calls[0]![0] as {
      publicKey: PublicKeyCredentialRequestOptions;
    };
    expect(seen(publicKey.challenge)).toEqual([1, 2, 3]);
    expect(seen(publicKey.allowCredentials![0]!.id)).toEqual([4, 5]);
    expect(publicKey.rpId).toBe("gelabber.example");
    expect(publicKey.userVerification).toBe("required");

    expect(signed).toEqual({
      id: "BAU",
      rawId: "BAU",
      type: "public-key",
      response: {
        authenticatorData: "Bgc",
        clientDataJSON: "CA",
        signature: "CQoL",
        userHandle: "-_8",
      },
      extensions: {},
    });
  });

  it("sends no user handle as null, and asks without a list", async () => {
    credentials.get.mockResolvedValue(assertion(null));
    const signed = await getPasskey({
      publicKey: { challenge: "AQID", rpId: "gelabber.example" },
    });
    expect(signed.response.userHandle).toBeNull();
    const { publicKey } = credentials.get.mock.calls[0]![0] as {
      publicKey: PublicKeyCredentialRequestOptions;
    };
    expect(publicKey).not.toHaveProperty("allowCredentials");
  });

  it("calls a closed or aborted prompt cancelled, and nothing else", async () => {
    for (const name of ["NotAllowedError", "AbortError"]) {
      credentials.get.mockRejectedValue(new DOMException("", name));
      await expect(getPasskey(REQUEST)).rejects.toMatchObject({
        reason: "cancelled",
      });
    }
    credentials.get.mockResolvedValue(null);
    await expect(getPasskey(REQUEST)).rejects.toBeInstanceOf(
      PasskeyPromptError,
    );
    const wrongSite = new DOMException("rp id", "SecurityError");
    credentials.get.mockRejectedValue(wrongSite);
    await expect(getPasskey(REQUEST)).rejects.toBe(wrongSite);
  });
});
