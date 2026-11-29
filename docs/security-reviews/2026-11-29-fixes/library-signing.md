# Security review 2026-11-29: signed library releases (TL-1)

(Working notes; completed at the end of the stream.)

## The signed message

`latest.json` gains three fields: `not_after`, `sig` and `key`.

    message = transcript("housewright/v1/library-release",
        u32be(library_format),
        version, commit, published, bundle, sha256,
        u64be(size),
        not_after)

`transcript` is the existing `crates/crypto/src/primitives.rs` helper:
`u32be(len(label)) || label || u32be(len(p)) || p ...`, so no field can
bleed into the next. Text fields are their UTF-8 bytes exactly as they
appear in `latest.json` (no trimming, no case folding). `sig` is the
Ed25519 signature over `message` (64 bytes, lowercase hex), `key` the
32-byte public key (lowercase hex). Verified with `verify_strict`, and
`key` must be one of the compiled-in `TRUSTED_LIBRARY_KEYS`.
