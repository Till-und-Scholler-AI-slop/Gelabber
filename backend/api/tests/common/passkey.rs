//! A software passkey for the tests of GEL-262: an ES256 key that answers
//! `navigator.credentials.create` and `.get` the way a browser hands the
//! authenticator's result to the page, with attestation `none`.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use gelabber_api::AppState;
use gelabber_api::auth::passkeys;
use p256::SecretKey;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::elliptic_curve::sec1::ToSec1Point;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The instance's `APP_PUBLIC_URL`, and so the origin the browser reports.
pub const ORIGIN: &str = "https://chat.example.org";
const RP_ID: &str = "chat.example.org";

/// Gives `state` a public URL, and with it a relying party.
pub fn available(state: &mut AppState) {
    let url = url::Url::parse(ORIGIN).unwrap();
    state.webauthn = passkeys::relying_party(&url);
    assert!(state.webauthn.is_some());
    state.public_url = Some(url);
}

/// One credential on one authenticator.
#[derive(Clone)]
pub struct SoftKey {
    key: SigningKey,
    pub credential_id: Vec<u8>,
    /// What the relying party asked the authenticator to keep: the account.
    user_handle: Vec<u8>,
    /// The signature counter, one up for each assertion.
    pub counter: u32,
}

impl SoftKey {
    /// Creates a credential for the `options` of `register/start` and
    /// answers the `credential` for `register/finish`.
    pub fn create(options: &Value) -> (Self, Value) {
        let public_key = &options["publicKey"];
        assert_eq!(public_key["rp"]["id"], RP_ID, "{options}");
        let user_handle = bytes(&public_key["user"]["id"]);
        let secret = loop {
            let bytes: [u8; 32] = rand::random();
            if let Ok(secret) = SecretKey::from_slice(&bytes) {
                break secret;
            }
        };
        let credential_id: [u8; 16] = rand::random();
        let point = secret.public_key().to_sec1_point(false);
        let point = point.as_bytes();
        // COSE_Key: kty EC2, alg ES256, crv P-256, x, y.
        let cose_key = map(&[
            (int(1), int(2)),
            (int(3), int(-7)),
            (int(-1), int(1)),
            (int(-2), byte_string(&point[1..33])),
            (int(-3), byte_string(&point[33..65])),
        ]);
        let mut auth_data = Sha256::digest(RP_ID).to_vec();
        // User present, user verified, attested credential data.
        auth_data.push(0x01 | 0x04 | 0x40);
        auth_data.extend(0u32.to_be_bytes());
        auth_data.extend([0u8; 16]);
        auth_data.extend(u16::try_from(credential_id.len()).unwrap().to_be_bytes());
        auth_data.extend(credential_id);
        auth_data.extend(cose_key);
        let attestation = map(&[
            (text("fmt"), text("none")),
            (text("attStmt"), map(&[])),
            (text("authData"), byte_string(&auth_data)),
        ]);
        let client_data = client_data("webauthn.create", public_key);
        let id = B64.encode(credential_id);
        let credential = json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": {
                "attestationObject": B64.encode(attestation),
                "clientDataJSON": B64.encode(client_data),
            },
            "extensions": {},
        });
        let key = Self {
            key: SigningKey::from(secret),
            credential_id: credential_id.to_vec(),
            user_handle,
            counter: 0,
        };
        (key, credential)
    }

    /// From now on names the account `user_id` as its user handle, as a
    /// tampered authenticator could.
    pub fn claim(&mut self, user_id: &str) {
        self.user_handle = uuid::Uuid::parse_str(user_id).unwrap().as_bytes().to_vec();
    }

    /// Signs the challenge of the `options` of `login/start` and answers
    /// the `credential` for `login/finish`.
    pub fn get(&mut self, options: &Value) -> Value {
        let public_key = &options["publicKey"];
        assert_eq!(public_key["rpId"], RP_ID, "{options}");
        if let Some(allowed) = public_key["allowCredentials"].as_array() {
            let ids: Vec<Vec<u8>> = allowed.iter().map(|c| bytes(&c["id"])).collect();
            assert!(
                ids.is_empty() || ids.contains(&self.credential_id),
                "the relying party does not offer this credential: {options}"
            );
        }
        self.counter += 1;
        let mut auth_data = Sha256::digest(RP_ID).to_vec();
        // User present, user verified.
        auth_data.push(0x01 | 0x04);
        auth_data.extend(self.counter.to_be_bytes());
        let client_data = client_data("webauthn.get", public_key);
        let mut signed = auth_data.clone();
        signed.extend(Sha256::digest(&client_data));
        let signature: Signature = self.key.sign(&signed);
        let id = B64.encode(&self.credential_id);
        json!({
            "id": id,
            "rawId": id,
            "type": "public-key",
            "response": {
                "authenticatorData": B64.encode(auth_data),
                "clientDataJSON": B64.encode(client_data),
                "signature": B64.encode(der(&signature)),
                "userHandle": B64.encode(&self.user_handle),
            },
            "extensions": {},
        })
    }
}

fn client_data(kind: &str, public_key: &Value) -> Vec<u8> {
    let challenge = public_key["challenge"].as_str().expect("a challenge");
    json!({ "type": kind, "challenge": challenge, "origin": ORIGIN, "crossOrigin": false })
        .to_string()
        .into_bytes()
}

fn bytes(value: &Value) -> Vec<u8> {
    B64.decode(value.as_str().expect("base64url"))
        .expect("base64url without padding")
}

/// ASN.1 `SEQUENCE { INTEGER r, INTEGER s }`, as WebAuthn carries ES256.
fn der(signature: &Signature) -> Vec<u8> {
    let raw = signature.to_bytes();
    let integer = |half: &[u8]| {
        let start = half.iter().position(|b| *b != 0).unwrap_or(half.len() - 1);
        let mut value = half[start..].to_vec();
        if value[0] & 0x80 != 0 {
            value.insert(0, 0);
        }
        let mut out = vec![0x02, u8::try_from(value.len()).unwrap()];
        out.extend(value);
        out
    };
    let mut body = integer(&raw[..32]);
    body.extend(integer(&raw[32..]));
    let mut out = vec![0x30, u8::try_from(body.len()).unwrap()];
    out.extend(body);
    out
}

/// The few CBOR items an attestation object and a COSE key need.
fn head(major: u8, length: usize) -> Vec<u8> {
    let major = major << 5;
    match length {
        0..24 => vec![major | u8::try_from(length).unwrap()],
        24..256 => vec![major | 24, u8::try_from(length).unwrap()],
        _ => {
            let mut out = vec![major | 25];
            out.extend(u16::try_from(length).unwrap().to_be_bytes());
            out
        }
    }
}

fn int(value: i64) -> Vec<u8> {
    match usize::try_from(value) {
        Ok(positive) => head(0, positive),
        Err(_) => head(1, usize::try_from(-1 - value).unwrap()),
    }
}

fn byte_string(value: &[u8]) -> Vec<u8> {
    let mut out = head(2, value.len());
    out.extend(value);
    out
}

fn text(value: &str) -> Vec<u8> {
    let mut out = head(3, value.len());
    out.extend(value.as_bytes());
    out
}

fn map(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let mut out = head(5, entries.len());
    for (key, value) in entries {
        out.extend(key);
        out.extend(value);
    }
    out
}
