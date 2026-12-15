pub(crate) struct JsonReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonReader<'a> {
    #[inline(always)]
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    #[inline(always)]
    pub(crate) fn is_eof(&self) -> bool {
        self.pos == self.bytes.len()
    }

    #[inline(always)]
    pub(crate) fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    #[inline(always)]
    pub(crate) fn expect_byte(&mut self, expected: u8) -> Option<()> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&expected) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    #[inline(always)]
    pub(crate) fn try_byte(&mut self, expected: u8) -> bool {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub(crate) fn try_null(&mut self) -> bool {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"null") {
            self.pos += 4;
            true
        } else {
            false
        }
    }

    #[inline(always)]
    pub(crate) fn read_bool(&mut self) -> Option<bool> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"true") {
            self.pos += 4;
            Some(true)
        } else if self.bytes[self.pos..].starts_with(b"false") {
            self.pos += 5;
            Some(false)
        } else {
            None
        }
    }

    #[inline(always)]
    pub(crate) fn read_opt_str(&mut self) -> Option<Option<String>> {
        if self.try_null() {
            Some(None)
        } else {
            Some(Some(self.read_plain_str()?.to_string()))
        }
    }

    #[inline(always)]
    pub(crate) fn read_plain_str(&mut self) -> Option<&'a str> {
        self.expect_byte(b'"')?;
        let rest = &self.bytes[self.pos..];
        let end = rest.iter().position(|&b| b == b'"' || b == b'\\' || b < 0x20)?;
        if rest[end] != b'"' {
            return None;
        }
        let slice = &rest[..end];
        self.pos += end + 1;
        std::str::from_utf8(slice).ok()
    }

    #[inline(always)]
    pub(crate) fn read_u64(&mut self) -> Option<u64> {
        self.skip_ws();
        let start = self.pos;
        let mut acc: u64 = 0;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                acc = acc.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
                self.pos += 1;
            } else {
                break;
            }
        }
        (self.pos > start).then_some(acc)
    }
}
