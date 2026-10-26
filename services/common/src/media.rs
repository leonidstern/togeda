//! Upload limits shared by the api and media-jobs (CD-78, ENG-57); the
//! web client and the media edge use the same numbers.

/// Largest accepted file: 2,000,000,000 bytes (decimal, not GiB).
pub const MAX_FILE_BYTES: i64 = 2_000_000_000;
/// Files up to this size go up in one PUT; larger ones in parts.
pub const SINGLE_PUT_MAX: i64 = 16 << 20;
/// Multipart part size.
pub const PART_SIZE: i64 = 8 << 20;
