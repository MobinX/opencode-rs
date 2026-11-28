//! Robustness/property checks for the JSONC parser.

fn next(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

#[test]
fn jsonc_stripping_never_panics_on_arbitrary_input() {
    let alphabet = b"{}[]\",:/\\ \n\t/*abc123";
    let mut seed = 0x1234_5678_9abc_def0u64;
    for _ in 0..2000 {
        let len = (next(&mut seed) % 80) as usize;
        let input: String = (0..len)
            .map(|_| alphabet[(next(&mut seed) as usize) % alphabet.len()] as char)
            .collect();
        let output = opencode_util::jsonc::strip_comments(&input);
        assert!(output.is_char_boundary(output.len()));
    }
}
