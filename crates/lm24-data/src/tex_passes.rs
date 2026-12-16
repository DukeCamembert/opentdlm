//! The texture passes: the 2nd texture (the lit pass), the material colour and the remaining fields
//! of the `.tex`, from `lemans.exe` and `d3ddll.dll`.
//!
//! The three drawing functions of the track mesh (`FUN_0044fa50`, `FUN_0044d570` and
//! `FUN_0044f020`) draw the 2nd texture of a material (`material + 0x10`) in a second pass, when it
//! exists and the detail option is on.

//
// Addresses
//

/// The material type (bits `0..4` of `+0x0D` of the face) that goes to the transparency bucket (`&
/// 0x400` in the type table).
pub const TRANSPARENT_KIND: u8 = 10;
