use crate::VaultError;
use ring::rand::{SecureRandom, SystemRandom};

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{}:;,.?";

pub fn fill_random(buf: &mut [u8]) -> Result<(), VaultError> {
    let rng = SystemRandom::new();
    rng.fill(buf)
        .map_err(|_| VaultError::Crypto("system CSPRNG failure".to_string()))
}

pub fn random_hex(num_bytes: usize) -> Result<String, VaultError> {
    let mut bytes = vec![0u8; num_bytes];
    fill_random(&mut bytes)?;
    let mut hex = String::with_capacity(num_bytes * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

pub fn generate_password(length: usize, include_symbols: bool) -> String {
    let len = length.clamp(8, 128);
    let rng = SystemRandom::new();

    let mut groups: Vec<&[u8]> = vec![LOWER, UPPER, DIGITS];
    if include_symbols {
        groups.push(SYMBOLS);
    }
    let mut alphabet = Vec::with_capacity(96);
    for group in &groups {
        alphabet.extend_from_slice(group);
    }

    let mut chars = Vec::with_capacity(len);
    for group in &groups {
        chars.push(pick_uniform(&rng, group));
    }
    while chars.len() < len {
        chars.push(pick_uniform(&rng, &alphabet));
    }

    for i in (1..chars.len()).rev() {
        let j = random_index(&rng, i + 1);
        chars.swap(i, j);
    }

    String::from_utf8(chars).unwrap_or_default()
}

fn pick_uniform(rng: &SystemRandom, set: &[u8]) -> u8 {
    set[random_index(rng, set.len())]
}

fn random_index(rng: &SystemRandom, bound: usize) -> usize {
    let bound_u32 = bound as u32;
    let limit = u32::MAX - (u32::MAX % bound_u32);
    let mut buf = [0u8; 4];
    loop {
        if rng.fill(&mut buf).is_err() {
            return 0;
        }
        let val = u32::from_le_bytes(buf);
        if val < limit {
            return (val % bound_u32) as usize;
        }
    }
}
