use crate::aes256::Aes256;
use crate::generator::fill_random;
use crate::kdbx_header::{
    COMPRESSION_GZIP, COMPRESSION_NONE, INNER_STREAM_NONE, INNER_STREAM_SALSA20,
    build_header_bytes, decode_hashed_blocks, encode_hashed_blocks, parse_header, sha256_array,
};
use crate::kdbx_xml::parse_kdbx_xml;
use crate::kdbx_xml_write::serialize_kdbx_xml;
use crate::salsa20::Salsa20;
use crate::{VaultEntry, VaultError};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use ring::digest::{Context, SHA256};
use std::io::{Read, Write};

pub use crate::kdbx_header::{AES256_CIPHER_UUID, KDBX_MAGIC, KDBX_VERSION_3_1};

pub const DEFAULT_TRANSFORM_ROUNDS: u64 = 100_000;

pub fn encrypt_kdbx(entries: &[VaultEntry], master_password: &str) -> Result<Vec<u8>, VaultError> {
    encrypt_kdbx_with_rounds(entries, master_password, DEFAULT_TRANSFORM_ROUNDS)
}

pub fn encrypt_kdbx_with_rounds(
    entries: &[VaultEntry],
    master_password: &str,
    transform_rounds: u64,
) -> Result<Vec<u8>, VaultError> {
    let mut master_seed = [0u8; 32];
    let mut transform_seed = [0u8; 32];
    let mut encryption_iv = [0u8; 16];
    let mut protected_stream_key = [0u8; 32];
    let mut stream_start_bytes = [0u8; 32];

    fill_random(&mut master_seed)?;
    fill_random(&mut transform_seed)?;
    fill_random(&mut encryption_iv)?;
    fill_random(&mut protected_stream_key)?;
    fill_random(&mut stream_start_bytes)?;

    let header_bytes = build_header_bytes(
        &master_seed,
        &transform_seed,
        transform_rounds,
        &encryption_iv,
        &protected_stream_key,
        &stream_start_bytes,
    );
    let header_hash = sha256_array(&header_bytes);

    let mut salsa = Salsa20::for_kdbx_protected_stream(&protected_stream_key);
    let xml = serialize_kdbx_xml(entries, &header_hash, &mut salsa);

    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(xml.as_bytes())?;
    let compressed = gz.finish()?;

    let mut plain_payload = Vec::with_capacity(32 + compressed.len() + 128);
    plain_payload.extend_from_slice(&stream_start_bytes);
    encode_hashed_blocks(&compressed, &mut plain_payload);

    let master_key = derive_master_key(master_password, &master_seed, &transform_seed, transform_rounds);
    let cipher = Aes256::new(&master_key);
    let encrypted = cipher.cbc_encrypt(&encryption_iv, &plain_payload);

    let mut out = header_bytes;
    out.extend_from_slice(&encrypted);
    Ok(out)
}

pub fn decrypt_kdbx(data: &[u8], master_password: &str) -> Result<Vec<VaultEntry>, VaultError> {
    let (header, body_offset) = parse_header(data)?;
    let ciphertext = &data[body_offset..];

    let master_key = derive_master_key(
        master_password,
        &header.master_seed,
        &header.transform_seed,
        header.transform_rounds,
    );
    let cipher = Aes256::new(&master_key);
    let plaintext = cipher.cbc_decrypt(&header.encryption_iv, ciphertext)?;

    if plaintext.len() < 32 || plaintext[..32] != header.stream_start_bytes {
        return Err(VaultError::InvalidPassword);
    }

    let raw_stream = decode_hashed_blocks(&plaintext[32..])?;
    let xml_bytes = match header.compression {
        COMPRESSION_NONE => raw_stream,
        COMPRESSION_GZIP => {
            let mut decoder = GzDecoder::new(&raw_stream[..]);
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|e| VaultError::InvalidFormat(format!("gzip decode error: {e}")))?;
            out
        }
        other => {
            return Err(VaultError::InvalidFormat(format!(
                "unsupported compression flag: {other}"
            )));
        }
    };

    let xml = String::from_utf8(xml_bytes)
        .map_err(|_| VaultError::InvalidFormat("XML payload is not valid UTF-8".into()))?;

    let mut salsa = match header.inner_stream_id {
        INNER_STREAM_NONE => None,
        INNER_STREAM_SALSA20 => Some(Salsa20::for_kdbx_protected_stream(
            &header.protected_stream_key,
        )),
        other => {
            return Err(VaultError::InvalidFormat(format!(
                "unsupported inner stream id: {other}"
            )));
        }
    };

    let parsed = parse_kdbx_xml(&xml, salsa.as_mut())?;
    if let Some(expected_hash) = parsed.header_hash
        && expected_hash.as_slice() != header.header_hash
    {
        return Err(VaultError::InvalidFormat("header hash mismatch".into()));
    }
    Ok(parsed.entries)
}

fn derive_master_key(
    password: &str,
    master_seed: &[u8; 32],
    transform_seed: &[u8; 32],
    rounds: u64,
) -> [u8; 32] {
    let pw_hash = sha256_array(password.as_bytes());
    let composite_key = sha256_array(&pw_hash);

    let aes = Aes256::new(transform_seed);
    let mut left = [0u8; 16];
    let mut right = [0u8; 16];
    left.copy_from_slice(&composite_key[..16]);
    right.copy_from_slice(&composite_key[16..]);

    for _ in 0..rounds {
        aes.encrypt_block(&mut left);
        aes.encrypt_block(&mut right);
    }

    let mut transformed_ctx = Context::new(&SHA256);
    transformed_ctx.update(&left);
    transformed_ctx.update(&right);
    let transformed_key = transformed_ctx.finish();

    let mut master_ctx = Context::new(&SHA256);
    master_ctx.update(master_seed);
    master_ctx.update(transformed_key.as_ref());
    let final_hash = master_ctx.finish();

    let mut key = [0u8; 32];
    key.copy_from_slice(final_hash.as_ref());
    key
}
