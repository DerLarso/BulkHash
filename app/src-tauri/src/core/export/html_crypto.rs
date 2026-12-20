use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::core::io::bulk_hash_error::BulkHashError;

/// Format version of the encrypted standalone HTML report envelope.
pub const HTML_ENVELOPE_VERSION: u8 = 1;

/// Cipher identifier stored in the encrypted HTML envelope.
pub const HTML_ENVELOPE_CIPHER: &str = "AES-256-GCM";

/// Key derivation identifier stored in the encrypted HTML envelope.
pub const HTML_ENVELOPE_KDF: &str = "PBKDF2-HMAC-SHA256";

/// OWASP-recommended default PBKDF2-HMAC-SHA256 iteration count (600,000 iterations).
///
/// Runs in ~80–200 ms via browser-native Web Crypto API (`crypto.subtle`) while providing
/// strong offline brute-force resistance for shared standalone `.html` reports.
pub const HTML_REPORT_DEFAULT_PBKDF2_ITERATIONS: u32 = 600_000;

/// Minimum PBKDF2 iteration count accepted for production HTML report encryption.
pub const HTML_REPORT_MIN_PBKDF2_ITERATIONS: u32 = 100_000;

/// Maximum PBKDF2 iteration count accepted to avoid accidental `DoS` during export or decryption.
pub const HTML_REPORT_MAX_PBKDF2_ITERATIONS: u32 = 2_000_000;

/// Salt length in bytes (128-bit random salt per report).
pub const HTML_ENVELOPE_SALT_LEN: usize = 16;

/// AES-256-GCM nonce/IV length in bytes (96-bit standard NIST SP 800-38D nonce).
pub const HTML_ENVELOPE_IV_LEN: usize = 12;

/// AES-256 key length in bytes.
const AES_256_KEY_LEN: usize = 32;

/// SHA-256 block size in bytes (RFC 2104).
const SHA256_BLOCK_LEN: usize = 64;

/// SHA-256 digest size in bytes.
const SHA256_DIGEST_LEN: usize = 32;

/// Self-describing encrypted payload embedded into password-protected standalone HTML reports.
///
/// Decrypted directly in the user's browser via Web Crypto API (`PBKDF2` + `AES-GCM`) or the
/// bundled pure-JS fallback when `crypto.subtle` is unavailable (e.g., restricted `file://` or
/// non-HTTPS intranet contexts).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HtmlEncryptedEnvelope {
    /// Envelope schema version (`1`).
    pub v: u8,
    /// AEAD algorithm identifier (`"AES-256-GCM"`).
    pub alg: String,
    /// Password KDF identifier (`"PBKDF2-HMAC-SHA256"`).
    pub kdf: String,
    /// PBKDF2-HMAC-SHA256 iteration count.
    pub iter: u32,
    /// Base64-encoded random 16-byte KDF salt.
    pub salt: String,
    /// Base64-encoded random 12-byte AES-GCM nonce/IV.
    pub iv: String,
    /// Base64-encoded AES-256-GCM ciphertext with appended 16-byte authentication tag.
    pub ct: String,
}

/// Builds the domain-separated Associated Authenticated Data (AAD) binding the envelope header
/// fields to the AES-256-GCM authentication tag so tampering with metadata is detected.
#[must_use]
pub fn build_html_envelope_aad(
    version: u8,
    kdf: &str,
    iterations: u32,
    salt_b64: &str,
    iv_b64: &str,
) -> Vec<u8> {
    format!("BulkHash:html-report:v{version}|{kdf}|{iterations}|{salt_b64}|{iv_b64}").into_bytes()
}

/// Derives a 256-bit key using RFC 2898 PBKDF2-HMAC-SHA256.
///
/// Precomputes the inner and outer padded SHA-256 states once per derivation so 600,000
/// iterations execute rapidly in Rust without redundant block XOR passes.
pub fn derive_pbkdf2_hmac_sha256_key(
    password: &[u8],
    salt: &[u8],
    iterations: u32,
) -> Result<Zeroizing<[u8; AES_256_KEY_LEN]>, BulkHashError> {
    if iterations == 0 {
        return Err(BulkHashError::InvalidEncryptionParameters(String::from(
            "PBKDF2 iteration count must be greater than zero",
        )));
    }

    // Prepare RFC 2104 inner/outer SHA-256 base states once.
    let mut key_block = Zeroizing::new([0u8; SHA256_BLOCK_LEN]);
    if password.len() > SHA256_BLOCK_LEN {
        let hashed = Sha256::digest(password);
        key_block[..SHA256_DIGEST_LEN].copy_from_slice(&hashed);
    } else {
        key_block[..password.len()].copy_from_slice(password);
    }

    let mut ipad = Zeroizing::new([0x36u8; SHA256_BLOCK_LEN]);
    let mut opad = Zeroizing::new([0x5cu8; SHA256_BLOCK_LEN]);
    for i in 0..SHA256_BLOCK_LEN {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner_base = Sha256::new();
    inner_base.update(*ipad);
    let mut outer_base = Sha256::new();
    outer_base.update(*opad);

    // Since dkLen = 32 == SHA-256 digest length, only block index i = 1 (big-endian u32) is needed.
    let mut inner = inner_base.clone();
    inner.update(salt);
    inner.update(1u32.to_be_bytes());
    let inner_hash = inner.finalize();

    let mut outer = outer_base.clone();
    outer.update(inner_hash);
    let mut u_block = Zeroizing::new([0u8; SHA256_DIGEST_LEN]);
    u_block.copy_from_slice(&outer.finalize());

    let mut derived = Zeroizing::new([0u8; AES_256_KEY_LEN]);
    derived.copy_from_slice(&*u_block);

    for _ in 1..iterations {
        let mut inner_iter = inner_base.clone();
        inner_iter.update(*u_block);
        let h_in = inner_iter.finalize();

        let mut outer_iter = outer_base.clone();
        outer_iter.update(h_in);
        let h_out = outer_iter.finalize();

        u_block.copy_from_slice(&h_out);
        for (dst, byte) in derived.iter_mut().zip(u_block.iter()) {
            *dst ^= *byte;
        }
    }

    Ok(derived)
}

fn fill_random_bytes(dest: &mut [u8]) -> Result<(), BulkHashError> {
    getrandom::fill(dest).map_err(|err| {
        BulkHashError::EncryptionFailed(format!(
            "OS CSPRNG failed while generating random bytes for HTML report encryption: {err}"
        ))
    })
}

/// Encrypts `plaintext` with `password` using PBKDF2-HMAC-SHA256 + AES-256-GCM and returns a
/// self-contained [`HtmlEncryptedEnvelope`].
///
/// # Errors
///
/// Returns [`BulkHashError::EmptyPassword`] if `password` is empty,
/// [`BulkHashError::InvalidEncryptionParameters`] if `iterations` is outside
/// [`HTML_REPORT_MIN_PBKDF2_ITERATIONS`]..=[`HTML_REPORT_MAX_PBKDF2_ITERATIONS`], or
/// [`BulkHashError::EncryptionFailed`] on CSPRNG/AEAD failure.
pub fn encrypt_html_payload(
    plaintext: &[u8],
    password: &str,
    iterations: u32,
) -> Result<HtmlEncryptedEnvelope, BulkHashError> {
    if password.is_empty() {
        return Err(BulkHashError::EmptyPassword);
    }
    if !(HTML_REPORT_MIN_PBKDF2_ITERATIONS..=HTML_REPORT_MAX_PBKDF2_ITERATIONS)
        .contains(&iterations)
    {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "PBKDF2 iteration count {iterations} is outside allowed range {HTML_REPORT_MIN_PBKDF2_ITERATIONS}..={HTML_REPORT_MAX_PBKDF2_ITERATIONS}"
        )));
    }

    let mut salt = [0u8; HTML_ENVELOPE_SALT_LEN];
    fill_random_bytes(&mut salt)?;
    let mut iv = [0u8; HTML_ENVELOPE_IV_LEN];
    fill_random_bytes(&mut iv)?;

    encrypt_html_payload_with_params(plaintext, password, iterations, &salt, &iv)
}

/// Deterministic helper used internally and by unit tests to encrypt with explicit salt & nonce.
pub(crate) fn encrypt_html_payload_with_params(
    plaintext: &[u8],
    password: &str,
    iterations: u32,
    salt: &[u8; HTML_ENVELOPE_SALT_LEN],
    iv: &[u8; HTML_ENVELOPE_IV_LEN],
) -> Result<HtmlEncryptedEnvelope, BulkHashError> {
    if password.is_empty() {
        return Err(BulkHashError::EmptyPassword);
    }

    let key = derive_pbkdf2_hmac_sha256_key(password.as_bytes(), salt, iterations)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|err| {
        BulkHashError::EncryptionFailed(format!("failed to initialize AES-256-GCM cipher: {err}"))
    })?;

    let salt_b64 = BASE64_STANDARD.encode(salt);
    let iv_b64 = BASE64_STANDARD.encode(iv);
    let aad = build_html_envelope_aad(
        HTML_ENVELOPE_VERSION,
        HTML_ENVELOPE_KDF,
        iterations,
        &salt_b64,
        &iv_b64,
    );

    let nonce = Nonce::from(*iv);
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|err| {
            BulkHashError::EncryptionFailed(format!(
                "AES-256-GCM encryption failed for HTML report payload: {err}"
            ))
        })?;

    Ok(HtmlEncryptedEnvelope {
        v: HTML_ENVELOPE_VERSION,
        alg: String::from(HTML_ENVELOPE_CIPHER),
        kdf: String::from(HTML_ENVELOPE_KDF),
        iter: iterations,
        salt: salt_b64,
        iv: iv_b64,
        ct: BASE64_STANDARD.encode(ciphertext),
    })
}

/// Decrypts an [`HtmlEncryptedEnvelope`] using `password`, verifying the AES-256-GCM tag and AAD.
///
/// # Errors
///
/// Returns [`BulkHashError::EmptyPassword`], [`BulkHashError::InvalidEncryptionParameters`], or
/// [`BulkHashError::DecryptionFailed`] if the password is wrong or the envelope was tampered with.
pub fn decrypt_html_payload(
    envelope: &HtmlEncryptedEnvelope,
    password: &str,
) -> Result<Vec<u8>, BulkHashError> {
    if password.is_empty() {
        return Err(BulkHashError::EmptyPassword);
    }
    if envelope.v != HTML_ENVELOPE_VERSION {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "unsupported HTML envelope version: {}",
            envelope.v
        )));
    }
    if envelope.alg != HTML_ENVELOPE_CIPHER {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "unsupported HTML envelope cipher: {}",
            envelope.alg
        )));
    }
    if envelope.kdf != HTML_ENVELOPE_KDF {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "unsupported HTML envelope KDF: {}",
            envelope.kdf
        )));
    }
    if envelope.iter == 0 || envelope.iter > HTML_REPORT_MAX_PBKDF2_ITERATIONS {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "invalid PBKDF2 iteration count: {}",
            envelope.iter
        )));
    }

    let salt = BASE64_STANDARD
        .decode(&envelope.salt)
        .map_err(|err| BulkHashError::InvalidEncryptionParameters(format!("invalid salt: {err}")))?;
    if salt.len() != HTML_ENVELOPE_SALT_LEN {
        return Err(BulkHashError::InvalidEncryptionParameters(format!(
            "salt must be exactly {HTML_ENVELOPE_SALT_LEN} bytes"
        )));
    }

    let iv = BASE64_STANDARD
        .decode(&envelope.iv)
        .map_err(|err| BulkHashError::InvalidEncryptionParameters(format!("invalid IV: {err}")))?;
    let iv_array: [u8; HTML_ENVELOPE_IV_LEN] = iv.try_into().map_err(|_| {
        BulkHashError::InvalidEncryptionParameters(String::from("IV must be exactly 12 bytes"))
    })?;

    let ciphertext = BASE64_STANDARD.decode(&envelope.ct).map_err(|err| {
        BulkHashError::DecryptionFailed(format!("invalid base64 ciphertext: {err}"))
    })?;
    if ciphertext.len() < 16 {
        return Err(BulkHashError::DecryptionFailed(String::from(
            "ciphertext is shorter than the 16-byte AES-GCM authentication tag",
        )));
    }

    let key = derive_pbkdf2_hmac_sha256_key(password.as_bytes(), &salt, envelope.iter)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|err| {
        BulkHashError::DecryptionFailed(format!("failed to initialize AES-256-GCM cipher: {err}"))
    })?;

    let aad = build_html_envelope_aad(
        envelope.v,
        &envelope.kdf,
        envelope.iter,
        &envelope.salt,
        &envelope.iv,
    );
    let nonce = Nonce::from(iv_array);

    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| {
            BulkHashError::DecryptionFailed(String::from(
                "invalid password or corrupted encrypted HTML report",
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; SHA256_DIGEST_LEN] {
        let mut key_block = Zeroizing::new([0u8; SHA256_BLOCK_LEN]);
        if key.len() > SHA256_BLOCK_LEN {
            let hashed = Sha256::digest(key);
            key_block[..SHA256_DIGEST_LEN].copy_from_slice(&hashed);
        } else {
            key_block[..key.len()].copy_from_slice(key);
        }

        let mut ipad = Zeroizing::new([0x36u8; SHA256_BLOCK_LEN]);
        let mut opad = Zeroizing::new([0x5cu8; SHA256_BLOCK_LEN]);
        for i in 0..SHA256_BLOCK_LEN {
            ipad[i] ^= key_block[i];
            opad[i] ^= key_block[i];
        }

        let mut inner = Sha256::new();
        inner.update(*ipad);
        inner.update(data);
        let inner_digest = inner.finalize();

        let mut outer = Sha256::new();
        outer.update(*opad);
        outer.update(inner_digest);
        let outer_digest = outer.finalize();

        let mut out = [0u8; SHA256_DIGEST_LEN];
        out.copy_from_slice(&outer_digest);
        out
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_case_2() {
        // RFC 4231 Test Case 2 ("Jefe" / "what do ya want for nothing?")
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            hex::encode(mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn pbkdf2_hmac_sha256_matches_rfc7914_and_ietf_vectors() {
        // Standard PBKDF2-HMAC-SHA256 test vectors (dkLen = 32):
        // password="password", salt="salt", c=1
        let k1 = derive_pbkdf2_hmac_sha256_key(b"password", b"salt", 1).expect("c=1");
        assert_eq!(
            hex::encode(*k1),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );

        // password="password", salt="salt", c=2
        let k2 = derive_pbkdf2_hmac_sha256_key(b"password", b"salt", 2).expect("c=2");
        assert_eq!(
            hex::encode(*k2),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );

        // password="password", salt="salt", c=4096
        let k4096 = derive_pbkdf2_hmac_sha256_key(b"password", b"salt", 4096).expect("c=4096");
        assert_eq!(
            hex::encode(*k4096),
            "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a"
        );

        // Long password (> 64 bytes) to exercise SHA-256 key-hashing branch
        let long_pw = b"passwordPASSWORDpasswordPASSWORDpasswordPASSWORDpasswordPASSWORDpassword";
        let salt = b"saltSALTsaltSALTsaltSALTsaltSALTsalt";
        let k_long = derive_pbkdf2_hmac_sha256_key(long_pw, salt, 2).expect("long pw");
        assert_eq!(k_long.len(), 32);
        // Verify consistency with standalone hmac_sha256 for c=1
        let k_long_1 = derive_pbkdf2_hmac_sha256_key(long_pw, salt, 1).expect("long pw c=1");
        let mut salt_block = salt.to_vec();
        salt_block.extend_from_slice(&1u32.to_be_bytes());
        assert_eq!(*k_long_1, hmac_sha256(long_pw, &salt_block));
    }

    #[test]
    fn encrypt_and_decrypt_roundtrip_and_tamper_detection() {
        let secret = br#"{"title":"Confidential Release","files":[{"path":"secret/key.pem"}]}"#;
        let envelope = encrypt_html_payload(
            secret,
            "S3cur3!Passw0rd#2026",
            HTML_REPORT_MIN_PBKDF2_ITERATIONS,
        )
        .expect("encrypt html payload");

        assert_eq!(envelope.v, HTML_ENVELOPE_VERSION);
        assert_eq!(envelope.alg, HTML_ENVELOPE_CIPHER);
        assert_eq!(envelope.kdf, HTML_ENVELOPE_KDF);
        assert_eq!(envelope.iter, HTML_REPORT_MIN_PBKDF2_ITERATIONS);
        assert!(!envelope.ct.contains("Confidential"));
        assert!(!envelope.ct.contains("key.pem"));

        let decrypted =
            decrypt_html_payload(&envelope, "S3cur3!Passw0rd#2026").expect("decrypt payload");
        assert_eq!(decrypted, secret);

        // Wrong password must fail authentication
        let wrong = decrypt_html_payload(&envelope, "wrong-password");
        assert!(matches!(wrong, Err(BulkHashError::DecryptionFailed(_))));

        // Tampering with iteration count (AAD binding) must fail authentication
        let mut tampered_iter = envelope.clone();
        tampered_iter.iter = HTML_REPORT_MIN_PBKDF2_ITERATIONS + 1;
        assert!(matches!(
            decrypt_html_payload(&tampered_iter, "S3cur3!Passw0rd#2026"),
            Err(BulkHashError::DecryptionFailed(_))
        ));

        // Oversized salt (> 16 bytes) must be rejected before key derivation
        let mut oversized_salt = envelope.clone();
        oversized_salt.salt = BASE64_STANDARD.encode([0x42u8; HTML_ENVELOPE_SALT_LEN + 1]);
        assert!(matches!(
            decrypt_html_payload(&oversized_salt, "S3cur3!Passw0rd#2026"),
            Err(BulkHashError::InvalidEncryptionParameters(_))
        ));

        // Tampering with ciphertext byte must fail authentication
        let mut tampered_ct = envelope;
        let mut raw_ct = BASE64_STANDARD.decode(&tampered_ct.ct).unwrap();
        raw_ct[0] ^= 0x01;
        tampered_ct.ct = BASE64_STANDARD.encode(raw_ct);
        assert!(matches!(
            decrypt_html_payload(&tampered_ct, "S3cur3!Passw0rd#2026"),
            Err(BulkHashError::DecryptionFailed(_))
        ));
    }

    #[test]
    fn rejects_empty_password_and_invalid_iterations() {
        assert!(matches!(
            encrypt_html_payload(b"hello", "", HTML_REPORT_MIN_PBKDF2_ITERATIONS),
            Err(BulkHashError::EmptyPassword)
        ));
        assert!(matches!(
            encrypt_html_payload(b"hello", "pass", 0),
            Err(BulkHashError::InvalidEncryptionParameters(_))
        ));
        assert!(matches!(
            encrypt_html_payload(b"hello", "pass", 1),
            Err(BulkHashError::InvalidEncryptionParameters(_))
        ));
        assert!(matches!(
            encrypt_html_payload(b"hello", "pass", HTML_REPORT_MIN_PBKDF2_ITERATIONS - 1),
            Err(BulkHashError::InvalidEncryptionParameters(_))
        ));
        assert!(matches!(
            encrypt_html_payload(b"hello", "pass", HTML_REPORT_MAX_PBKDF2_ITERATIONS + 1),
            Err(BulkHashError::InvalidEncryptionParameters(_))
        ));
    }
}
