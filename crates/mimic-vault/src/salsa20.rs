use ring::digest::{SHA256, digest};

pub const KDBX_SALSA20_IV: [u8; 8] = [0xE8, 0x30, 0x09, 0x4B, 0x97, 0x20, 0x5D, 0x2A];

const SIGMA: [u32; 4] = [0x6170_7865, 0x3320_646E, 0x7962_2D32, 0x6B20_6574];

pub struct Salsa20 {
    state: [u32; 16],
    block: [u8; 64],
    pos: usize,
}

impl Salsa20 {
    pub fn new(key: &[u8; 32], nonce: &[u8; 8]) -> Self {
        let mut state = [0u32; 16];
        state[0] = SIGMA[0];
        state[1] = read_le_u32(&key[0..4]);
        state[2] = read_le_u32(&key[4..8]);
        state[3] = read_le_u32(&key[8..12]);
        state[4] = read_le_u32(&key[12..16]);
        state[5] = SIGMA[1];
        state[6] = read_le_u32(&nonce[0..4]);
        state[7] = read_le_u32(&nonce[4..8]);
        state[8] = 0;
        state[9] = 0;
        state[10] = SIGMA[2];
        state[11] = read_le_u32(&key[16..20]);
        state[12] = read_le_u32(&key[20..24]);
        state[13] = read_le_u32(&key[24..28]);
        state[14] = read_le_u32(&key[28..32]);
        state[15] = SIGMA[3];

        Self {
            state,
            block: [0u8; 64],
            pos: 64,
        }
    }

    pub fn for_kdbx_protected_stream(protected_stream_key: &[u8]) -> Self {
        let hash = digest(&SHA256, protected_stream_key);
        let mut key = [0u8; 32];
        key.copy_from_slice(hash.as_ref());
        Self::new(&key, &KDBX_SALSA20_IV)
    }

    pub fn apply_keystream(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            if self.pos >= 64 {
                self.refill_block();
            }
            *byte ^= self.block[self.pos];
            self.pos += 1;
        }
    }

    fn refill_block(&mut self) {
        let mut x = self.state;
        for _ in 0..10 {
            quarter_round(&mut x, 0, 4, 8, 12);
            quarter_round(&mut x, 5, 9, 13, 1);
            quarter_round(&mut x, 10, 14, 2, 6);
            quarter_round(&mut x, 15, 3, 7, 11);

            quarter_round(&mut x, 0, 1, 2, 3);
            quarter_round(&mut x, 5, 6, 7, 4);
            quarter_round(&mut x, 10, 11, 8, 9);
            quarter_round(&mut x, 15, 12, 13, 14);
        }

        for i in 0..16 {
            let word = x[i].wrapping_add(self.state[i]).to_le_bytes();
            self.block[i * 4..i * 4 + 4].copy_from_slice(&word);
        }

        self.state[8] = self.state[8].wrapping_add(1);
        if self.state[8] == 0 {
            self.state[9] = self.state[9].wrapping_add(1);
        }
        self.pos = 0;
    }
}

#[inline]
fn read_le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

#[inline]
fn quarter_round(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    x[b] ^= x[a].wrapping_add(x[d]).rotate_left(7);
    x[c] ^= x[b].wrapping_add(x[a]).rotate_left(9);
    x[d] ^= x[c].wrapping_add(x[b]).rotate_left(13);
    x[a] ^= x[d].wrapping_add(x[c]).rotate_left(18);
}
