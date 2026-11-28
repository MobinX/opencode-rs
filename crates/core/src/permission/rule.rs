//! Port of `packages/core/src/permission/rule.ts`.

/// Glob-ish matcher: `*` matches any sequence, `?` matches one character.
pub fn matches(pattern: &str, value: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let value: Vec<char> = value.chars().collect();
    let mut p = 0;
    let mut v = 0;
    let mut star: Option<usize> = None;
    let mut mark = 0;
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == value[v]) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            mark = v;
            p += 1;
        } else if let Some(index) = star {
            p = index + 1;
            mark += 1;
            v = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn wildcards() {
        assert!(matches("edit:*", "edit:src/main.rs"));
        assert!(matches("read:/tmp/*", "read:/tmp/a.txt"));
        assert!(!matches("edit:*", "bash:ls"));
        assert!(matches("*", "anything"));
    }
}
