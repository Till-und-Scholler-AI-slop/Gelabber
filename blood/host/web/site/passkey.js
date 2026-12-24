// Asks the browser for a passkey. Bytes travel as text, in the base64 of addresses without its `=`.
const bytes = s => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt(0))
const written = b => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
const MINUTES = 5 * 60_000

/** `ask` is a `model.Passkey.Ask`. With an owner it makes a passkey, otherwise one of those there are answers. */
export async function passkey({ wait, challenge, host, keys, owner }) {
  const known = keys.map(id => ({ type: 'public-key', id: bytes(id) }))
  if (!owner) {
    const got = await navigator.credentials.get({ publicKey: { challenge: bytes(challenge), rpId: host, allowCredentials: known, userVerification: 'required', timeout: MINUTES } })
    const r = got.response
    return { wait, id: got.id, client: written(r.clientDataJSON), data: written(r.authenticatorData), signature: written(r.signature) }
  }
  const made = await navigator.credentials.create({ publicKey: {
    challenge: bytes(challenge), rp: { id: host, name: 'Gelabber' }, user: { id: bytes(owner.id), name: owner.email, displayName: owner.name },
    // ES256, EdDSA, RS256.
    pubKeyCredParams: [-7, -8, -257].map(alg => ({ type: 'public-key', alg })), excludeCredentials: known, attestation: 'none', timeout: MINUTES,
    authenticatorSelection: { residentKey: 'required', requireResidentKey: true, userVerification: 'required' },
  } })
  return { wait, client: written(made.response.clientDataJSON), note: written(made.response.attestationObject) }
}
