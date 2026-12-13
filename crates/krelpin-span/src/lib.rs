use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    pub fn merge(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub note: Option<String>,
    pub is_warning: bool,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            note: None,
            is_warning: false,
        }
    }

    pub fn warning(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
            note: None,
            is_warning: true,
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    pub fn render(&self, filename: &str, source: &str) -> String {
        self.render_colored(filename, source, false)
    }

    pub fn render_colored(&self, filename: &str, source: &str, color: bool) -> String {
        let clamped_start = self.span.start.min(source.len());
        let (line, col, line_text) = byte_offset_to_line_col(source, clamped_start);
        let underline_len = if self.span.end > clamped_start && clamped_start < source.len() {
            let line_end = source[clamped_start..]
                .find('\n')
                .map(|i| clamped_start + i)
                .unwrap_or(source.len());
            self.span
                .end
                .min(line_end)
                .saturating_sub(clamped_start)
                .max(1)
        } else {
            1
        };

        let line_num_str = line.to_string();
        let pad = " ".repeat(line_num_str.len());
        let caret_pad = " ".repeat(col.saturating_sub(1));
        let carets = "^".repeat(underline_len);

        let (label, label_color, blue_bold, cyan_bold, bold, reset) = if self.is_warning {
            if color {
                ("warning", "\x1b[1;33m", "\x1b[1;34m", "\x1b[1;36m", "\x1b[1m", "\x1b[0m")
            } else {
                ("warning", "", "", "", "", "")
            }
        } else if color {
            ("error", "\x1b[1;31m", "\x1b[1;34m", "\x1b[1;36m", "\x1b[1m", "\x1b[0m")
        } else {
            ("error", "", "", "", "", "")
        };

        let mut out = format!(
            "{label_color}{label}{reset}{bold}: {msg}{reset}\n\
             {pad}{blue_bold}-->{reset} {filename}:{line}:{col}\n\
             {pad} {blue_bold}|{reset}\n\
             {blue_bold}{line_num_str} |{reset} {line_text}\n\
             {pad} {blue_bold}|{reset} {caret_pad}{label_color}{carets}{reset}",
            msg = self.message
        );
        if let Some(note) = &self.note {
            out.push_str(&format!(
                "\n{pad} {blue_bold}={reset} {cyan_bold}note{reset}: {note}"
            ));
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

fn byte_offset_to_line_col(source: &str, offset: usize) -> (usize, usize, &str) {
    let clamped = offset.min(source.len());
    let prefix = &source[..clamped];
    let line_idx = prefix.bytes().filter(|&b| b == b'\n').count();
    let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = source[line_start..]
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(source.len());
    let col = clamped.saturating_sub(line_start) + 1;
    (line_idx + 1, col, &source[line_start..line_end])
}
