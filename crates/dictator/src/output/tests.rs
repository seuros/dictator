use super::byte_to_line_col;

#[test]
fn byte_to_line_col_counts_unicode_and_preserves_invalid_offset_fallback() {
    let src = "é\r\n🦀x\n";
    assert_eq!(byte_to_line_col(src, 0), (1, 1));
    assert_eq!(byte_to_line_col(src, 3), (1, 3));
    assert_eq!(byte_to_line_col(src, 4), (2, 1));
    assert_eq!(byte_to_line_col(src, 8), (2, 2));
    for offset in [1, 6, src.len(), usize::MAX] {
        assert_eq!(byte_to_line_col(src, offset), (3, 1));
    }
}
