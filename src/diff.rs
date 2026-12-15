//! Zero-based, half-open ranges into the original snapshots. Keep line endings
//! in the tokens so final-newline and CRLF changes remain visible.
use gix_imara_diff::{Algorithm, Diff, InternedInput};

pub(crate) fn hunks(left: &str, right: &str) -> Vec<[u32; 4]> {
    let input = InternedInput::new(left, right);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    diff.hunks()
        .map(|h| [h.before.start, h.before.end, h.after.start, h.after.end])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_coordinates() {
        assert_eq!(hunks("", "a\nb\n"), [[0, 0, 0, 2]]);
        assert_eq!(hunks("a\n", ""), [[0, 1, 0, 0]]);
        assert_eq!(
            hunks("a\nb\nc\n", "a\nx\ny\nc\nz"),
            [[1, 2, 1, 3], [3, 3, 4, 5]]
        );
        assert_eq!(hunks("a\r\nb", "a\nb\n"), [[0, 2, 0, 2]]);
        assert!(hunks("文\n", "文\n").is_empty());
    }
}
