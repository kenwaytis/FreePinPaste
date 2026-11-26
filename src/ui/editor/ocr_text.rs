/// Join OCR lines, without reflowing whitespace inside a line or guessing paragraphs.
pub(super) fn remove_line_breaks(text: &str, preserve_paragraphs: bool) -> String {
    if !text.contains('\n') {
        return text.to_owned();
    }
    let mut result = String::with_capacity(text.len());
    let mut blank_line = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            blank_line = true;
            continue;
        }
        if !result.is_empty() {
            if blank_line && preserve_paragraphs {
                result.push_str("\n\n");
            } else if needs_word_space(&result, line) {
                result.push(' ');
            }
        }
        result.push_str(line);
        blank_line = false;
    }
    result
}

// Chinese wraps join directly; an English word (or sentence) boundary needs a space.
fn needs_word_space(left: &str, right: &str) -> bool {
    left.ends_with(|c: char| c.is_ascii_alphanumeric() || ".,;:!?)]".contains(c))
        && right.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '(')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_wrapped_lines_without_changing_internal_spaces() {
        let text = "识别\r\n结果：\r\nHello  there,\r\n world!";
        assert_eq!(
            remove_line_breaks(text, true),
            "识别结果：Hello  there, world!"
        );
        assert_eq!(remove_line_breaks("  单行  ", false), "  单行  ");
    }

    #[test]
    fn paragraph_preference_applies_only_at_blank_lines() {
        let text = "\nFirst\nline\n  \n\nSecond\nline\n";
        assert_eq!(remove_line_breaks(text, true), "First line\n\nSecond line");
        assert_eq!(remove_line_breaks(text, false), "First line Second line");
    }
}
