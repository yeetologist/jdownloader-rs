use super::{Error, Result};
use std::sync::LazyLock;

fn twice(x: u8) -> u8 {
    (x << 1) ^ (0x1b & 0u8.wrapping_sub(x >> 7))
}
fn product(mut a: u8, mut b: u8) -> u8 {
    let mut result = 0;
    for _ in 0..8 {
        result ^= a & 0u8.wrapping_sub(b & 1);
        a = twice(a);
        b >>= 1;
    }
    result
}
static BOXES: LazyLock<([u8; 256], [u8; 256])> = LazyLock::new(|| {
    let mut forward = [0; 256];
    let mut inverse = [0; 256];
    for i in 0..=255u8 {
        let mut x = i;
        for _ in 0..6 {
            x = product(product(x, x), i);
        }
        x = product(x, x);
        let y =
            x ^ x.rotate_left(1) ^ x.rotate_left(2) ^ x.rotate_left(3) ^ x.rotate_left(4) ^ 0x63;
        forward[usize::from(i)] = y;
        inverse[usize::from(y)] = i;
    }
    (forward, inverse)
});

fn schedule(key: &[u8]) -> Result<Vec<u8>> {
    if !matches!(key.len(), 16 | 32) {
        return Err(Error::Protocol);
    }
    let mut keys = key.to_vec();
    let mut round = 1;
    while keys.len() < 16 * (7 + key.len() / 4) {
        let n = keys.len();
        let mut word = [keys[n - 4], keys[n - 3], keys[n - 2], keys[n - 1]];
        if n.is_multiple_of(16) {
            word = word.map(|b| BOXES.0[usize::from(b)]);
            if n.is_multiple_of(key.len()) {
                word.rotate_left(1);
                word[0] ^= round;
                round = twice(round);
            }
        }
        for b in word {
            keys.push(b ^ keys[keys.len() - key.len()]);
        }
    }
    Ok(keys)
}
fn mix(column: &mut [u8]) {
    let x = twice(twice(column[0] ^ column[2]));
    let y = twice(twice(column[1] ^ column[3]));
    let v = [column[0] ^ x, column[1] ^ y, column[2] ^ x, column[3] ^ y];
    let sum = v[0] ^ v[1] ^ v[2] ^ v[3];
    for i in 0..4 {
        column[i] = v[i] ^ sum ^ twice(v[i] ^ v[(i + 1) % 4]);
    }
}
pub(super) fn decrypt(key: &[u8], data: &mut [u8], mut iv: Option<[u8; 16]>) -> Result<()> {
    if data.is_empty() || !data.len().is_multiple_of(16) {
        return Err(Error::Protocol);
    }
    let keys = schedule(key)?;
    for chunk in data.as_chunks_mut::<16>().0 {
        let cipher = *chunk;
        let mut block = cipher;
        for (round, k) in keys.as_chunks::<16>().0.iter().enumerate().rev() {
            for (b, r) in block.iter_mut().zip(k) {
                *b ^= *r;
            }
            if round == 0 {
                break;
            }
            if round + 1 < keys.len() / 16 {
                for col in block.as_chunks_mut::<4>().0 {
                    mix(col);
                }
            }
            let prev = block;
            for (i, b) in block.iter_mut().enumerate() {
                *b = BOXES.1[usize::from(prev[(i + 16 - 4 * (i % 4)) % 16])];
            }
        }
        if let Some(last) = iv {
            for (b, r) in block.iter_mut().zip(last) {
                *b ^= r;
            }
            iv = Some(cipher);
        }
        chunk.copy_from_slice(&block);
    }
    Ok(())
}
