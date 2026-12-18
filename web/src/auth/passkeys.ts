// Passkeys and security keys (GEL-262): the browser's WebAuthn prompt, fed
// with the options webauthn-rs answers and answering the JSON it reads.
// Binary fields travel as base64url without padding both ways. Plain
// WebAuthn Level 2 only: `PublicKeyCredential.parse*FromJSON` and `toJSON`
// are missing in some browsers this client supports.

/** Binary data as webauthn-rs writes and reads it: base64url, no padding. */
type Base64Url = string;

type DescriptorJSON = Omit<PublicKeyCredentialDescriptor, "id"> & {
  id: Base64Url;
};

/** `options` of `POST /api/auth/passkeys/register/start`. */
export type CreationOptionsJSON = {
  publicKey: Omit<
    PublicKeyCredentialCreationOptions,
    "challenge" | "user" | "excludeCredentials"
  > & {
    challenge: Base64Url;
    user: Omit<PublicKeyCredentialUserEntity, "id"> & { id: Base64Url };
    excludeCredentials?: DescriptorJSON[];
  };
};

/** `options` of `POST /api/auth/passkey/login/start`. Only `publicKey`
 * reaches the browser; `mediation` is ignored. */
export type RequestOptionsJSON = {
  publicKey: Omit<
    PublicKeyCredentialRequestOptions,
    "challenge" | "allowCredentials"
  > & {
    challenge: Base64Url;
    allowCredentials?: DescriptorJSON[];
  };
};

/** A new credential, as webauthn-rs's `RegisterPublicKeyCredential`. */
export type RegistrationJSON = {
  id: string;
  rawId: Base64Url;
  type: string;
  response: {
    attestationObject: Base64Url;
    clientDataJSON: Base64Url;
    transports?: string[];
  };
  extensions: AuthenticationExtensionsClientOutputs;
};

/** A signed challenge, as webauthn-rs's `PublicKeyCredential`. */
export type AssertionJSON = {
  id: string;
  rawId: Base64Url;
  type: string;
  response: {
    authenticatorData: Base64Url;
    clientDataJSON: Base64Url;
    signature: Base64Url;
    userHandle: Base64Url | null;
  };
  extensions: AuthenticationExtensionsClientOutputs;
};

/**
 * The prompt ended without a credential: `cancelled` when the person closed
 * it (or it timed out), `known` when the authenticator already holds a
 * passkey of this account.
 */
export class PasskeyPromptError extends Error {
  readonly reason: "cancelled" | "known";
  constructor(reason: "cancelled" | "known") {
    super(`The passkey prompt ended: ${reason}`);
    this.name = "PasskeyPromptError";
    this.reason = reason;
  }
}

/** Whether this browser can use passkeys at all. */
export function passkeysSupported(): boolean {
  return (
    typeof globalThis.PublicKeyCredential === "function" &&
    typeof globalThis.navigator?.credentials?.get === "function"
  );
}

export function fromBase64Url(value: Base64Url): ArrayBuffer {
  const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
  const binary = atob(base64.padEnd(Math.ceil(base64.length / 4) * 4, "="));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
  return bytes.buffer;
}

export function toBase64Url(data: ArrayBuffer): Base64Url {
  let binary = "";
  for (const byte of new Uint8Array(data)) binary += String.fromCharCode(byte);
  return btoa(binary)
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
}

function descriptors(
  list: DescriptorJSON[] | undefined,
): PublicKeyCredentialDescriptor[] | undefined {
  return list?.map((item) => ({ ...item, id: fromBase64Url(item.id) }));
}

export function creationOptions({
  publicKey,
}: CreationOptionsJSON): PublicKeyCredentialCreationOptions {
  const { excludeCredentials, ...rest } = publicKey;
  return {
    ...rest,
    challenge: fromBase64Url(publicKey.challenge),
    user: { ...publicKey.user, id: fromBase64Url(publicKey.user.id) },
    ...(excludeCredentials
      ? { excludeCredentials: descriptors(excludeCredentials) }
      : {}),
  };
}

export function requestOptions({
  publicKey,
}: RequestOptionsJSON): PublicKeyCredentialRequestOptions {
  const { allowCredentials, ...rest } = publicKey;
  return {
    ...rest,
    challenge: fromBase64Url(publicKey.challenge),
    ...(allowCredentials
      ? { allowCredentials: descriptors(allowCredentials) }
      : {}),
  };
}

/** Runs the prompt; a closed prompt becomes `PasskeyPromptError`. */
async function prompt(
  run: () => Promise<Credential | null>,
): Promise<PublicKeyCredential> {
  let credential: Credential | null;
  try {
    credential = await run();
  } catch (error) {
    // NotAllowedError covers "closed", "timed out" and "nothing matched";
    // browsers keep them apart on purpose.
    if (error instanceof DOMException) {
      if (error.name === "NotAllowedError" || error.name === "AbortError")
        throw new PasskeyPromptError("cancelled");
      if (error.name === "InvalidStateError")
        throw new PasskeyPromptError("known");
    }
    throw error;
  }
  if (credential === null) throw new PasskeyPromptError("cancelled");
  return credential as PublicKeyCredential;
}

/** Creates a passkey for the options `register/start` answered. */
export async function createPasskey(
  options: CreationOptionsJSON,
): Promise<RegistrationJSON> {
  const credential = await prompt(() =>
    navigator.credentials.create({ publicKey: creationOptions(options) }),
  );
  const response = credential.response as AuthenticatorAttestationResponse;
  // Firefox before 119 has no getTransports; the field is optional.
  const transports =
    typeof response.getTransports === "function"
      ? response.getTransports()
      : undefined;
  return {
    id: credential.id,
    rawId: toBase64Url(credential.rawId),
    type: credential.type,
    response: {
      attestationObject: toBase64Url(response.attestationObject),
      clientDataJSON: toBase64Url(response.clientDataJSON),
      ...(transports ? { transports } : {}),
    },
    extensions: credential.getClientExtensionResults(),
  };
}

/** Signs the challenge `login/start` answered with a passkey. */
export async function getPasskey(
  options: RequestOptionsJSON,
): Promise<AssertionJSON> {
  const credential = await prompt(() =>
    navigator.credentials.get({ publicKey: requestOptions(options) }),
  );
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    id: credential.id,
    rawId: toBase64Url(credential.rawId),
    type: credential.type,
    response: {
      authenticatorData: toBase64Url(response.authenticatorData),
      clientDataJSON: toBase64Url(response.clientDataJSON),
      signature: toBase64Url(response.signature),
      userHandle: response.userHandle ? toBase64Url(response.userHandle) : null,
    },
    extensions: credential.getClientExtensionResults(),
  };
}
