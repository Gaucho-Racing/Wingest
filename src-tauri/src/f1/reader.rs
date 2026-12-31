use super::DecodeError;

pub(crate) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub(crate) fn at(buf: &'a [u8], offset: usize) -> Result<Self, DecodeError> {
        if offset > buf.len() {
            return Err(DecodeError::Truncated {
                needed: offset,
                available: buf.len(),
            });
        }
        Ok(Self { buf, pos: offset })
    }

    pub(crate) fn skip(&mut self, len: usize) -> Result<(), DecodeError> {
        self.take(len).map(|_| ())
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(len).ok_or(DecodeError::Truncated {
            needed: usize::MAX,
            available: self.buf.len(),
        })?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated {
            needed: end,
            available: self.buf.len(),
        })?;
        self.pos = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    pub(crate) fn i8(&mut self) -> Result<i8, DecodeError> {
        Ok(i8::from_le_bytes(self.array()?))
    }

    pub(crate) fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(crate) fn i16(&mut self) -> Result<i16, DecodeError> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    pub(crate) fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub(crate) fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    pub(crate) fn bytes<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        self.array()
    }

    pub(crate) fn u16x4(&mut self) -> Result<[u16; 4], DecodeError> {
        Ok([self.u16()?, self.u16()?, self.u16()?, self.u16()?])
    }

    pub(crate) fn f32x4(&mut self) -> Result<[f32; 4], DecodeError> {
        Ok([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
    }

    pub(crate) fn u8x4(&mut self) -> Result<[u8; 4], DecodeError> {
        self.array()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian_values() {
        let buf = [0x34, 0x12, 0x00, 0x00, 0x80, 0x3f, 0xff];
        let mut reader = Reader::new(&buf);
        assert_eq!(reader.u16().unwrap(), 0x1234);
        assert_eq!(reader.f32().unwrap(), 1.0);
        assert_eq!(reader.i8().unwrap(), -1);
    }

    #[test]
    fn reports_truncation_without_panicking() {
        let buf = [0u8; 3];
        let mut reader = Reader::new(&buf);
        assert_eq!(
            reader.u32(),
            Err(DecodeError::Truncated {
                needed: 4,
                available: 3
            })
        );
        assert!(Reader::at(&buf, 4).is_err());
        let mut reader = Reader::at(&buf, 3).unwrap();
        assert!(reader.u8().is_err());
        assert!(reader.skip(usize::MAX).is_err());
    }
}
