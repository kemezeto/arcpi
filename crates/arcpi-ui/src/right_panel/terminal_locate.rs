//! 识别终端输出里的「文件:行[:列]」「文件(行,列)」和 Python 调用栈位置。
//!
//! 对齐 Winc `app/terminal/locate.rs` 的识别规则：带行号的路径至少包含 `/`、`\` 或 `.`，
//! 避免把时间与 `localhost:8080` 误认为文件；路径存在与否由调用方检查。

/// 一行里认出的一处文件位置；列号按终端格子计。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Location {
    pub start: usize,
    pub end: usize,
    pub path: String,
    pub line: Option<usize>,
    pub col: Option<usize>,
}

/// 路径里可以出现的字符（不含空格：无法可靠识别时宁可漏掉）。
fn path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~' | '+' | '@' | '\\')
}

/// 把一行文字拆成非零宽字符及其起始格子。
fn cells(text: &str) -> (Vec<char>, Vec<usize>, usize) {
    let mut chars = Vec::with_capacity(text.len());
    let mut cols = Vec::with_capacity(text.len());
    let mut col = 0usize;
    for (c, width) in arcpi_pty::width::cells(text) {
        if width == 0 {
            continue;
        }
        chars.push(c);
        cols.push(col);
        col += width;
    }
    (chars, cols, col)
}

fn trim_dots(text: &[char], start: usize, mut end: usize) -> usize {
    while end > start + 1 && text[end - 1] == '.' {
        end -= 1;
    }
    end
}

/// 路径后紧跟的行列号：`:3:5`、`:3`、`(3,5)`、`(3)`。
fn position(text: &[char], at: usize) -> Option<(usize, Option<usize>, usize)> {
    let number = |from: usize| -> Option<(usize, usize)> {
        let digits = text[from.min(text.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let value: String = text[from..from + digits].iter().collect();
        let value = value.parse().ok().filter(|&v: &usize| v > 0)?;
        Some((value, from + digits))
    };
    match text.get(at)? {
        ':' => {
            let (line, after) = number(at + 1)?;
            if text.get(after) == Some(&':') {
                if let Some((col, stop)) = number(after + 1) {
                    return Some((line, Some(col), stop));
                }
            }
            Some((line, None, after))
        }
        '(' => {
            let (line, after) = number(at + 1)?;
            match text.get(after)? {
                ')' => Some((line, None, after + 1)),
                ',' => {
                    let (col, stop) = number(after + 1)?;
                    (text.get(stop) == Some(&')')).then_some((line, Some(col), stop + 1))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Python 的 `File "路径", line 3`。
fn python(text: &[char], col_of: &impl Fn(usize) -> usize) -> Vec<Location> {
    const HEAD: &str = "File \"";
    const LINE: &str = "\", line ";
    let s: String = text.iter().collect();
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(found) = s[from..].find(HEAD) {
        let head = from + found;
        let path_start = head + HEAD.len();
        let Some(close) = s[path_start..].find(LINE) else {
            break;
        };
        let path = &s[path_start..path_start + close];
        let digits_start = path_start + close + LINE.len();
        let digits: String = s[digits_start..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        from = digits_start.max(from + 1);
        if let Ok(line) = digits.parse::<usize>() {
            if line > 0 && !path.is_empty() && !path.starts_with('<') {
                let index = |byte: usize| s[..byte].chars().count();
                out.push(Location {
                    start: col_of(index(path_start)),
                    end: col_of(index(path_start) + path.chars().count()),
                    path: path.to_owned(),
                    line: Some(line),
                    col: None,
                });
            }
        }
    }
    out
}

/// 一行里所有带行号的文件位置，按出现顺序返回。
pub(crate) fn locations(text: &str) -> Vec<Location> {
    let (chars, cols, cell_end) = cells(text);
    let col_of = |i: usize| cols.get(i).copied().unwrap_or(cell_end);
    let mut out: Vec<Location> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if !path_char(chars[i]) || (i > 0 && path_char(chars[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        // 盘符后的冒号属于绝对路径，后续冒号才是行列号分隔符。
        let drive = chars.get(i).is_some_and(char::is_ascii_alphabetic)
            && chars.get(i + 1) == Some(&':')
            && matches!(chars.get(i + 2), Some('/' | '\\'));
        let mut end = i + usize::from(drive) * 2;
        while end < chars.len() && path_char(chars[end]) {
            end += 1;
        }
        let path_end = trim_dots(&chars, start, end);
        let path: String = chars[start..path_end].iter().collect();
        if path_end == end
            && (path.contains('/') || path.contains('\\') || path.contains('.'))
            && !path.ends_with(['/', '\\'])
        {
            if let Some((line, col, stop)) = position(&chars, end) {
                out.push(Location {
                    start: col_of(start),
                    end: col_of(stop),
                    path,
                    line: Some(line),
                    col,
                });
                i = stop;
                continue;
            }
        }
        i = end.max(i + 1);
    }
    for found in python(&chars, &col_of) {
        let at = out.partition_point(|item| item.start < found.start);
        match out.get_mut(at) {
            Some(same) if same.start == found.start => *same = found,
            _ => out.insert(at, found),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_compiler_and_windows_locations() {
        let rust = locations("  --> src/main.rs:12:5");
        assert_eq!(rust.len(), 1);
        assert_eq!(rust[0].path, "src/main.rs");
        assert_eq!(rust[0].line, Some(12));
        assert_eq!(rust[0].col, Some(5));
        assert_eq!(rust[0].start, 6);

        let windows = locations("D:\\work\\a.rs:3");
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].path, "D:\\work\\a.rs");
        assert_eq!(windows[0].line, Some(3));
        assert_eq!(windows[0].col, None);

        let tsc = locations("src/app.ts(10,2): error TS2304");
        assert_eq!(tsc.len(), 1);
        assert_eq!(tsc[0].path, "src/app.ts");
        assert_eq!(tsc[0].line, Some(10));
        assert_eq!(tsc[0].col, Some(2));
    }

    #[test]
    fn recognizes_python_traceback_and_ignores_times_and_localhost() {
        let py = locations("  File \"tools/run.py\", line 42, in main");
        assert_eq!(py.len(), 1);
        assert_eq!(py[0].path, "tools/run.py");
        assert_eq!(py[0].line, Some(42));

        assert!(locations("12:30:45 ready").is_empty());
        assert!(locations("http://localhost:8080/x")
            .iter()
            .all(|loc| loc.path != "localhost"));
    }
}
