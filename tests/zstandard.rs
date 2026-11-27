// Exercise the patched codec's upstream framing and allocation-bound tests.
#[path = "../vendor/terrio/src/zstandard.rs"]
#[allow(dead_code, unexpected_cfgs)]
mod codec;

#[test]
fn bounded_tile_decoder_matches_original_codec_across_block_boundaries() {
    for length in [0, 1, 8, 4095, 131071, 131072, 131073, 1048576] {
        let mut state = 0x12345678u32;
        let data: Vec<_> = (0..length)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                if i % 7 == 0 {
                    state as u8
                } else {
                    (i / 12) as u8
                }
            })
            .collect();
        for level in [1, 4] {
            let encoded = zrip::compress(&data, level).unwrap();
            for limit in [0, length / 2, length, length + 1] {
                assert_eq!(
                    codec::frames(&encoded, limit).unwrap(),
                    &data[..length.min(limit)]
                );
            }
            for position in (0..encoded.len()).step_by((encoded.len() / 7).max(1)) {
                let mut damaged = encoded.clone();
                damaged[position] ^= 0x80;
                let expected = zrip::decompress_with_limit(&damaged, length + 1);
                let actual = codec::frames(&damaged, length + 1);
                match (expected, actual) {
                    (Ok(expected), Ok(actual)) => assert_eq!(actual, expected),
                    (Err(_), Err(_)) => {}
                    (expected, actual) => panic!(
                        "decoder disagreement at {length}/{level}/{position}: {expected:?} vs {actual:?}"
                    ),
                }
            }
        }
    }
}
