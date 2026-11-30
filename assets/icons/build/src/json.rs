/// Minimal JSON subset value supporting objects and strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonValue {
    String(String),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            Self::Object(_) => None,
        }
    }

    pub fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            Self::Object(entries) => Some(entries),
            Self::String(_) => None,
        }
    }

    #[cfg(test)]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object()
            .and_then(|entries| entries.iter().find(|(k, _)| k == key).map(|(_, v)| v))
    }
}

/// Parses a JSON document restricted to objects and string values.
pub fn parse(input: &str) -> Result<JsonValue, String> {
    let mut parser = Parser {
        input,
        bytes: input.as_bytes(),
        pos: 0,
    };
    parser.skip_ws();
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!(
            "unexpected trailing JSON content at byte {}",
            parser.pos
        ));
    }
    Ok(value)
}

/// Formats `s` as a JSON string literal with proper escaping.
pub fn escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                // Writing to a String is infallible.
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        match self.peek() {
            Some(b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            Some(b) => Err(format!(
                "expected '{}' at byte {}, found '{}'",
                expected as char, self.pos, b as char
            )),
            None => Err(format!(
                "expected '{}' at byte {}, found end of input",
                expected as char, self.pos
            )),
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b) => Err(format!(
                "expected object or string at byte {}, found '{}'",
                self.pos, b as char
            )),
            None => Err(format!("unexpected end of input at byte {}", self.pos)),
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.expect_byte(b'{')?;
        self.skip_ws();
        let mut entries: Vec<(String, JsonValue)> = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(entries));
        }

        loop {
            self.skip_ws();
            let key_pos = self.pos;
            let key = self.parse_string()?;
            if entries.iter().any(|(existing, _)| existing == &key) {
                return Err(format!("duplicate JSON key \"{key}\" at byte {key_pos}"));
            }
            self.skip_ws();
            self.expect_byte(b':')?;
            self.skip_ws();
            let value = self.parse_value()?;
            entries.push((key, value));

            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b) => {
                    return Err(format!(
                        "expected ',' or '}}' at byte {}, found '{}'",
                        self.pos, b as char
                    ));
                }
                None => {
                    return Err(format!("unterminated JSON object at byte {}", self.pos));
                }
            }
        }

        Ok(JsonValue::Object(entries))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();

        loop {
            let Some(b) = self.peek() else {
                return Err(format!("unterminated JSON string at byte {}", self.pos));
            };
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.parse_escape()?;
                out.push(esc);
                continue;
            }
            if b < 0x20 {
                return Err(format!(
                    "unescaped control character 0x{b:02x} in JSON string at byte {}",
                    self.pos
                ));
            }
            // Copy contiguous unescaped UTF-8 characters up to the next quote, backslash, or control char.
            let start = self.pos;
            while let Some(&byte) = self.bytes.get(self.pos) {
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.input[start..self.pos]);
        }
    }

    fn parse_escape(&mut self) -> Result<char, String> {
        let Some(esc) = self.peek() else {
            return Err(format!("unterminated escape sequence at byte {}", self.pos));
        };
        self.pos += 1;
        match esc {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\x08'),
            b'f' => Ok('\x0c'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.parse_unicode_escape(),
            other => Err(format!(
                "invalid JSON escape '\\{}' at byte {}",
                other as char,
                self.pos - 1
            )),
        }
    }

    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        let code = self.read_hex4()?;
        if (0xD800..=0xDBFF).contains(&code) {
            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                return Err(format!(
                    "unpaired high surrogate 0x{code:04x} at byte {}",
                    self.pos
                ));
            }
            self.pos += 2;
            let low = self.read_hex4()?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return Err(format!(
                    "invalid low surrogate 0x{low:04x} at byte {}",
                    self.pos
                ));
            }
            let combined =
                0x10000 + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
            char::from_u32(combined)
                .ok_or_else(|| format!("invalid Unicode scalar value 0x{combined:06x}"))
        } else if (0xDC00..=0xDFFF).contains(&code) {
            Err(format!(
                "unexpected low surrogate 0x{code:04x} at byte {}",
                self.pos
            ))
        } else {
            char::from_u32(u32::from(code))
                .ok_or_else(|| format!("invalid Unicode scalar value 0x{code:04x}"))
        }
    }

    fn read_hex4(&mut self) -> Result<u16, String> {
        let end = self
            .pos
            .checked_add(4)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| format!("truncated \\u escape at byte {}", self.pos))?;
        let slice = std::str::from_utf8(&self.bytes[self.pos..end])
            .map_err(|_| format!("invalid UTF-8 in \\u escape at byte {}", self.pos))?;
        let val = u16::from_str_radix(slice, 16).map_err(|_| {
            format!(
                "invalid hex digits '{slice}' in \\u escape at byte {}",
                self.pos
            )
        })?;
        self.pos = end;
        Ok(val)
    }
}

#[cfg(test)]
mod tests {
    use super::{JsonValue, escape_string, parse};

    #[test]
    fn parses_nested_objects_preserving_key_order() {
        let src = r##"{
            "source": "dark",
            "roles": {
                "line": "#E5E7EB",
                "accent": "#60CDFF"
            }
        }"##;
        let parsed = parse(src).expect("valid JSON");
        assert_eq!(
            parsed.get("source").and_then(JsonValue::as_str),
            Some("dark")
        );
        let roles = parsed
            .get("roles")
            .and_then(JsonValue::as_object)
            .expect("roles object");
        assert_eq!(roles.len(), 2);
        assert_eq!(roles[0].0, "line");
        assert_eq!(roles[0].1.as_str(), Some("#E5E7EB"));
        assert_eq!(roles[1].0, "accent");
        assert_eq!(roles[1].1.as_str(), Some("#60CDFF"));
    }

    #[test]
    fn parses_escapes_and_surrogate_pairs() {
        let src = r#"{"a": "hi\"\\\/\n\u0041\uD83D\uDE00", "b": "café"}"#;
        let parsed = parse(src).expect("escaped JSON");
        assert_eq!(
            parsed.get("a").and_then(JsonValue::as_str),
            Some("hi\"\\/\nA😀")
        );
        assert_eq!(parsed.get("b").and_then(JsonValue::as_str), Some("café"));
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(parse(r#"{"a": "1",}"#).is_err());
        assert!(parse(r#"{"a": "1", "a": "2"}"#).is_err());
        assert!(parse(r#"{"a": 123}"#).is_err());
        assert!(parse(r#"{"a": []}"#).is_err());
        assert!(parse(r#"{"a": true}"#).is_err());
        assert!(parse(r#"{"a": "unclosed}"#).is_err());
        assert!(parse(r#"{} trailing"#).is_err());
    }

    #[test]
    fn rejects_malformed_unicode_escape_with_multibyte_utf8() {
        assert!(parse(r#""\uaéé""#).is_err());
    }

    #[test]
    fn escapes_strings_for_json_output() {
        assert_eq!(escape_string("a\"b\\c\n\x01"), "\"a\\\"b\\\\c\\n\\u0001\"");
    }
}
