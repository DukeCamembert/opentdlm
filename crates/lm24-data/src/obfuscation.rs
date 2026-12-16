//! The simple obfuscation of some game files.
//!
//! `hi.dat` (the records) and the level scripts `.ls` have the high bit (`0x80`) of each byte
//! toggled. It is a XOR, not setting or clearing the bit: those cannot be inverted and corrupt
//! binary data.

/// Returns a copy with bit `0x80` of each byte toggled. The same call applies and undoes the
/// transformation.
pub fn toggle_high_bit(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(|b| b ^ 0x80).collect()
}

/// Toggles bit `0x80` of each byte, in place.
pub fn toggle_high_bit_in_place(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        *b ^= 0x80;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_is_its_own_inverse() {
        let original = [0u8, 0x7F, 0x80, 0x94, 0xFF];
        let masked = toggle_high_bit(&original);
        assert_eq!(masked, [0x80, 0xFF, 0x00, 0x14, 0x7F]);
        assert_eq!(toggle_high_bit(&masked), original);
    }
}
