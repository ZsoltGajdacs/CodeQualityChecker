pub(super) struct Glob(Vec<Token>);

#[derive(Clone, Copy)]
enum Token {
    Literal(u16),
    One,
    Segment,
    Any,
    Directories,
}

const STAR: u16 = b'*' as u16;
const SLASH: u16 = b'/' as u16;
const QUESTION_MARK: u16 = b'?' as u16;
const LINE_FEED: u16 = b'\n' as u16;

impl Glob {
    pub(super) fn new(pattern: &str) -> Self {
        let pattern = pattern.replace('\\', "/");
        let mut units = pattern.encode_utf16().peekable();
        let mut tokens = Vec::new();
        while let Some(unit) = units.next() {
            tokens.push(match unit {
                STAR if units.next_if_eq(&STAR).is_some() => {
                    Token::double_star(units.next_if_eq(&SLASH).is_some())
                }
                STAR => Token::Segment,
                QUESTION_MARK => Token::One,
                _ => Token::Literal(unit),
            });
        }
        Self(tokens)
    }

    pub(super) fn matches(&self, path: &str) -> bool {
        let path: Vec<_> = path.encode_utf16().collect();
        let mut current = vec![false; path.len() + 1];
        current[0] = true;
        let mut next = current.clone();
        for token in &self.0 {
            token.advance(&path, &current, &mut next);
            std::mem::swap(&mut current, &mut next);
        }
        // The reference regex uses $, which also matches before a final line feed.
        current[path.len()] || path.last() == Some(&LINE_FEED) && current[path.len() - 1]
    }
}

impl Token {
    fn double_star(directories: bool) -> Self {
        if directories {
            Self::Directories
        } else {
            Self::Any
        }
    }

    fn advance(self, path: &[u16], current: &[bool], next: &mut [bool]) {
        match self {
            Self::Literal(expected) => advance_one(path, current, next, |unit| unit == expected),
            Self::One => advance_one(path, current, next, |unit| unit != SLASH),
            Self::Segment => advance_many(path, current, next, SLASH),
            Self::Any => advance_many(path, current, next, LINE_FEED),
            Self::Directories => advance_directories(path, current, next),
        }
    }
}

fn advance_one(path: &[u16], current: &[bool], next: &mut [bool], accepts: impl Fn(u16) -> bool) {
    next[0] = false;
    for (index, &unit) in path.iter().enumerate() {
        next[index + 1] = current[index] && accepts(unit);
    }
}

fn advance_many(path: &[u16], current: &[bool], next: &mut [bool], boundary: u16) {
    next[0] = current[0];
    for (index, &unit) in path.iter().enumerate() {
        next[index + 1] = current[index + 1] || next[index] && unit != boundary;
    }
}

fn advance_directories(path: &[u16], current: &[bool], next: &mut [bool]) {
    next[0] = current[0];
    let mut open_directory = current[0];
    for (index, &unit) in path.iter().enumerate() {
        next[index + 1] = current[index + 1] || open_directory && unit == SLASH;
        open_directory = current[index + 1] || open_directory && unit != LINE_FEED;
    }
}

#[cfg(test)]
mod tests {
    use super::Glob;

    #[test]
    fn double_star_can_skip_directories_and_single_star_stays_in_a_segment() {
        assert!(Glob::new("**/pom.xml").matches("pom.xml"));
        assert!(Glob::new("**/pom.xml").matches("example/second/pom.xml"));
        assert!(Glob::new(r"child\*.java").matches("child/Example.java"));
        assert!(!Glob::new(r"child\*.java").matches("child/nested/Example.java"));
        assert!(!Glob::new("**/pom.xml").matches("dir\nname/pom.xml"));
        assert!(Glob::new("file.??").matches("file.😀"));
        assert!(!Glob::new("file.?").matches("file.😀"));
    }
}
