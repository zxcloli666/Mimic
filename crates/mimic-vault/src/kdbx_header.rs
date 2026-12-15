use crate::VaultError;
use ring::digest::{SHA256, digest};

pub const KDBX_MAGIC: [u8; 8] = [0x03, 0xD9, 0xA2, 0x9A, 0x67, 0xFB, 0x4B, 0xB5];
pub const KDBX_VERSION_3_1: u32 = 0x0003_0001;
pub const AES256_CIPHER_UUID: [u8; 16] = [
    0x31, 0xC1, 0xF2, 0xE6, 0xBF, 0x71, 0x43, 0x50, 0xBE, 0x58, 0x05, 0x21, 0x6A, 0xFC, 0x5A, 0xFF,
];
const MAX_TRANSFORM_ROUNDS: u64 = 50_000_000;
const HASHED_BLOCK_SIZE: usize = 65_536;

pub const FIELD_END: u8 = 0;
pub const FIELD_CIPHER_ID: u8 = 2;
pub const FIELD_COMPRESSION: u8 = 3;
pub const FIELD_MASTER_SEED: u8 = 4;
pub const FIELD_TRANSFORM_SEED: u8 = 5;
pub const FIELD_TRANSFORM_ROUNDS: u8 = 6;
pub const FIELD_ENCRYPTION_IV: u8 = 7;
pub const FIELD_PROTECTED_STREAM_KEY: u8 = 8;
pub const FIELD_STREAM_START_BYTES: u8 = 9;
pub const FIELD_INNER_STREAM_ID: u8 = 10;

pub const COMPRESSION_NONE: u32 = 0;
pub const COMPRESSION_GZIP: u32 = 1;
pub const INNER_STREAM_NONE: u32 = 0;
pub const INNER_STREAM_SALSA20: u32 = 2;

pub struct KdbxHeader {
    pub compression: u32,
    pub master_seed: [u8; 32],
    pub transform_seed: [u8; 32],
    pub transform_rounds: u64,
    pub encryption_iv: [u8; 16],
    pub protected_stream_key: Vec<u8>,
    pub stream_start_bytes: [u8; 32],
    pub inner_stream_id: u32,
    pub header_hash: [u8; 32],
}

pub fn build_header_bytes(
    master_seed: &[u8; 32],
    transform_seed: &[u8; 32],
    transform_rounds: u64,
    encryption_iv: &[u8; 16],
    protected_stream_key: &[u8; 32],
    stream_start_bytes: &[u8; 32],
) -> Vec<u8> {
    let mut header = Vec::with_capacity(256);
    header.extend_from_slice(&KDBX_MAGIC);
    header.extend_from_slice(&KDBX_VERSION_3_1.to_le_bytes());
    write_tlv(&mut header, FIELD_CIPHER_ID, &AES256_CIPHER_UUID);
    write_tlv(&mut header, FIELD_COMPRESSION, &COMPRESSION_GZIP.to_le_bytes());
    write_tlv(&mut header, FIELD_MASTER_SEED, master_seed);
    write_tlv(&mut header, FIELD_TRANSFORM_SEED, transform_seed);
    write_tlv(&mut header, FIELD_TRANSFORM_ROUNDS, &transform_rounds.to_le_bytes());
    write_tlv(&mut header, FIELD_ENCRYPTION_IV, encryption_iv);
    write_tlv(&mut header, FIELD_PROTECTED_STREAM_KEY, protected_stream_key);
    write_tlv(&mut header, FIELD_STREAM_START_BYTES, stream_start_bytes);
    write_tlv(&mut header, FIELD_INNER_STREAM_ID, &INNER_STREAM_SALSA20.to_le_bytes());
    write_tlv(&mut header, FIELD_END, b"\r\n\r\n");
    header
}

pub fn parse_header(data: &[u8]) -> Result<(KdbxHeader, usize), VaultError> {
    if data.len() < 12 {
        return Err(VaultError::InvalidFormat("file too short".into()));
    }
    if data[..8] != KDBX_MAGIC {
        return Err(VaultError::InvalidFormat("invalid KDBX magic bytes".into()));
    }
    let version = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    let major = version >> 16;
    if major != 3 {
        return Err(VaultError::InvalidFormat(format!(
            "unsupported KDBX major version: {major} (expected KDBX 3.x)"
        )));
    }

    let mut pos = 12usize;
    let mut cipher_id: Option<[u8; 16]> = None;
    let mut compression: Option<u32> = None;
    let mut master_seed: Option<[u8; 32]> = None;
    let mut transform_seed: Option<[u8; 32]> = None;
    let mut transform_rounds: Option<u64> = None;
    let mut encryption_iv: Option<[u8; 16]> = None;
    let mut protected_stream_key: Option<Vec<u8>> = None;
    let mut stream_start_bytes: Option<[u8; 32]> = None;
    let mut inner_stream_id: Option<u32> = None;

    loop {
        if pos + 3 > data.len() {
            return Err(VaultError::InvalidFormat("truncated KDBX header".into()));
        }
        let field_id = data[pos];
        let len = u16::from_le_bytes([data[pos + 1], data[pos + 2]]) as usize;
        pos += 3;
        if pos + len > data.len() {
            return Err(VaultError::InvalidFormat("truncated KDBX header field".into()));
        }
        let val = &data[pos..pos + len];
        pos += len;

        match field_id {
            FIELD_END => break,
            FIELD_CIPHER_ID => cipher_id = Some(expect_array(val, "CipherID")?),
            FIELD_COMPRESSION => compression = Some(expect_u32(val, "CompressionFlags")?),
            FIELD_MASTER_SEED => master_seed = Some(expect_array(val, "MasterSeed")?),
            FIELD_TRANSFORM_SEED => transform_seed = Some(expect_array(val, "TransformSeed")?),
            FIELD_TRANSFORM_ROUNDS => transform_rounds = Some(expect_u64(val, "TransformRounds")?),
            FIELD_ENCRYPTION_IV => encryption_iv = Some(expect_array(val, "EncryptionIV")?),
            FIELD_PROTECTED_STREAM_KEY => protected_stream_key = Some(val.to_vec()),
            FIELD_STREAM_START_BYTES => {
                stream_start_bytes = Some(expect_array(val, "StreamStartBytes")?);
            }
            FIELD_INNER_STREAM_ID => inner_stream_id = Some(expect_u32(val, "InnerRandomStreamID")?),
            _ => {}
        }
    }

    if cipher_id != Some(AES256_CIPHER_UUID) {
        return Err(VaultError::InvalidFormat("unsupported cipher (expected AES-256)".into()));
    }
    let rounds = transform_rounds
        .ok_or_else(|| VaultError::InvalidFormat("missing TransformRounds".into()))?;
    if rounds == 0 || rounds > MAX_TRANSFORM_ROUNDS {
        return Err(VaultError::InvalidFormat("invalid TransformRounds count".into()));
    }

    let header = KdbxHeader {
        compression: compression
            .ok_or_else(|| VaultError::InvalidFormat("missing CompressionFlags".into()))?,
        master_seed: master_seed
            .ok_or_else(|| VaultError::InvalidFormat("missing MasterSeed".into()))?,
        transform_seed: transform_seed
            .ok_or_else(|| VaultError::InvalidFormat("missing TransformSeed".into()))?,
        transform_rounds: rounds,
        encryption_iv: encryption_iv
            .ok_or_else(|| VaultError::InvalidFormat("missing EncryptionIV".into()))?,
        protected_stream_key: protected_stream_key
            .ok_or_else(|| VaultError::InvalidFormat("missing ProtectedStreamKey".into()))?,
        stream_start_bytes: stream_start_bytes
            .ok_or_else(|| VaultError::InvalidFormat("missing StreamStartBytes".into()))?,
        inner_stream_id: inner_stream_id
            .ok_or_else(|| VaultError::InvalidFormat("missing InnerRandomStreamID".into()))?,
        header_hash: sha256_array(&data[..pos]),
    };

    Ok((header, pos))
}

pub fn encode_hashed_blocks(data: &[u8], out: &mut Vec<u8>) {
    let mut idx = 0u32;
    for chunk in data.chunks(HASHED_BLOCK_SIZE) {
        let hash = sha256_array(chunk);
        out.extend_from_slice(&idx.to_le_bytes());
        out.extend_from_slice(&hash);
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(chunk);
        idx = idx.wrapping_add(1);
    }
    out.extend_from_slice(&idx.to_le_bytes());
    out.extend_from_slice(&[0u8; 32]);
    out.extend_from_slice(&0u32.to_le_bytes());
}

pub fn decode_hashed_blocks(data: &[u8]) -> Result<Vec<u8>, VaultError> {
    let mut pos = 0usize;
    let mut expected_idx = 0u32;
    let mut out = Vec::new();

    loop {
        if pos + 40 > data.len() {
            return Err(VaultError::InvalidFormat("truncated hashed block header".into()));
        }
        let block_idx = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        let block_hash = &data[pos + 4..pos + 36];
        let block_len =
            u32::from_le_bytes([data[pos + 36], data[pos + 37], data[pos + 38], data[pos + 39]])
                as usize;
        pos += 40;

        if block_idx != expected_idx {
            return Err(VaultError::InvalidFormat("hashed block index mismatch".into()));
        }
        if block_len == 0 {
            if block_hash.iter().any(|&b| b != 0) {
                return Err(VaultError::InvalidFormat("invalid terminal block hash".into()));
            }
            return Ok(out);
        }
        if pos + block_len > data.len() {
            return Err(VaultError::InvalidFormat("truncated hashed block data".into()));
        }
        let chunk = &data[pos..pos + block_len];
        pos += block_len;

        if sha256_array(chunk) != block_hash {
            return Err(VaultError::InvalidFormat("hashed block integrity failure".into()));
        }
        out.extend_from_slice(chunk);
        expected_idx = expected_idx.wrapping_add(1);
    }
}

pub fn sha256_array(bytes: &[u8]) -> [u8; 32] {
    let d = digest(&SHA256, bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(d.as_ref());
    out
}

fn write_tlv(buf: &mut Vec<u8>, field_id: u8, data: &[u8]) {
    buf.push(field_id);
    buf.extend_from_slice(&(data.len() as u16).to_le_bytes());
    buf.extend_from_slice(data);
}

fn expect_array<const N: usize>(bytes: &[u8], name: &str) -> Result<[u8; N], VaultError> {
    if bytes.len() != N {
        return Err(VaultError::InvalidFormat(format!(
            "invalid {name} length: {} (expected {N})",
            bytes.len()
        )));
    }
    let mut arr = [0u8; N];
    arr.copy_from_slice(bytes);
    Ok(arr)
}

fn expect_u32(bytes: &[u8], name: &str) -> Result<u32, VaultError> {
    Ok(u32::from_le_bytes(expect_array::<4>(bytes, name)?))
}

fn expect_u64(bytes: &[u8], name: &str) -> Result<u64, VaultError> {
    Ok(u64::from_le_bytes(expect_array::<8>(bytes, name)?))
}
