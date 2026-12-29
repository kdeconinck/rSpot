// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Non-cryptographic 128-bit digest hashing for cache keys and checksums.

/// Two-lane 128-bit digest for fast definition, content, and integrity checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Digest128 {
    pub(super) lo: u64,
    pub(super) hi: u64,
}

pub(super) fn hash128(bytes: &[u8]) -> Digest128 {
    const K0: u64 = 0x9e3779b97f4a7c15;
    const K1: u64 = 0xbf58476d1ce4e5b9;
    const K2: u64 = 0x94d049bb133111eb;

    let mut lo = 0xcbf29ce484222325u64 ^ bytes.len() as u64;
    let mut hi = 0x517cc1b727220a95u64 ^ (bytes.len() as u64).wrapping_mul(K0);

    let (chunks, rem) = bytes.as_chunks::<8>();

    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);

        lo = (lo ^ word).wrapping_mul(K1).rotate_left(27);
        hi = hi.wrapping_add(word.wrapping_mul(K2)).rotate_left(31);
    }

    if !rem.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rem.len()].copy_from_slice(rem);
        let word = u64::from_le_bytes(tail);

        lo = (lo ^ word).wrapping_mul(K1).rotate_left(27);
        hi = hi.wrapping_add(word.wrapping_mul(K2)).rotate_left(31);
    }

    Digest128 {
        lo: mix64(lo ^ hi.rotate_left(13)),
        hi: mix64(hi ^ lo.rotate_right(19)),
    }
}

fn mix64(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}
