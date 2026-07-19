#[cfg(not(feature = "std"))]
use alloc::boxed::Box;
#[cfg(not(feature = "std"))]
use alloc::vec::Vec;

use bytes::{Buf, BufMut};

use crate::encoding::varint::{encode_varint, encoded_len_varint};
use crate::encoding::wire_type::WireType;
use crate::encoding::{decode_key, message, DecodeContext};
use crate::DecodeError;
use crate::EncodeError;

/// A Protocol Buffers message.
pub trait Message: Send + Sync {
    /// Encodes the message to a buffer.
    ///
    /// This method will panic if the buffer has insufficient capacity.
    ///
    /// Meant to be used only by `Message` implementations.
    #[doc(hidden)]
    fn encode_raw(&self, buf: &mut impl BufMut)
    where
        Self: Sized;

    /// Decodes a field from a buffer, and merges it into `self`.
    ///
    /// Meant to be used only by `Message` implementations.
    #[doc(hidden)]
    fn merge_field(
        &mut self,
        tag: u32,
        wire_type: WireType,
        buf: &mut impl Buf,
        ctx: DecodeContext,
    ) -> Result<(), DecodeError>
    where
        Self: Sized;

    /// Decodes a message from a contiguous byte slice.
    ///
    /// Generated implementations override this to use schema-specialized key
    /// dispatch. The default keeps hand-written `Message` implementations
    /// source-compatible.
    #[doc(hidden)]
    fn merge_raw(&mut self, buf: &mut &[u8], ctx: DecodeContext) -> Result<(), DecodeError>
    where
        Self: Sized,
    {
        while buf.has_remaining() {
            let (tag, wire_type) = decode_key(buf)?;
            self.merge_field(tag, wire_type, buf, ctx.clone())?;
        }
        Ok(())
    }

    /// Returns the encoded length of the message without a length delimiter.
    fn encoded_len(&self) -> usize;

    /// Encodes the message to a buffer.
    ///
    /// An error will be returned if the buffer does not have sufficient capacity.
    fn encode(&self, buf: &mut impl BufMut) -> Result<(), EncodeError>
    where
        Self: Sized,
    {
        let required = self.encoded_len();
        let remaining = buf.remaining_mut();
        if required > remaining {
            return Err(EncodeError::new(required, remaining));
        }

        self.encode_raw(buf);
        Ok(())
    }

    /// Encodes the message to a newly allocated buffer.
    fn encode_to_vec(&self) -> Vec<u8>
    where
        Self: Sized,
    {
        let mut buf = Vec::with_capacity(self.encoded_len());

        self.encode_raw(&mut buf);
        buf
    }

    /// Encodes the message with a length-delimiter to a buffer.
    ///
    /// An error will be returned if the buffer does not have sufficient capacity.
    fn encode_length_delimited(&self, buf: &mut impl BufMut) -> Result<(), EncodeError>
    where
        Self: Sized,
    {
        let len = self.encoded_len();
        let required = len + encoded_len_varint(len as u64);
        let remaining = buf.remaining_mut();
        if required > remaining {
            return Err(EncodeError::new(required, remaining));
        }
        encode_varint(len as u64, buf);
        self.encode_raw(buf);
        Ok(())
    }

    /// Encodes the message with a length-delimiter to a newly allocated buffer.
    fn encode_length_delimited_to_vec(&self) -> Vec<u8>
    where
        Self: Sized,
    {
        let len = self.encoded_len();
        let mut buf = Vec::with_capacity(len + encoded_len_varint(len as u64));

        encode_varint(len as u64, &mut buf);
        self.encode_raw(&mut buf);
        buf
    }

    /// Decodes an instance of the message from a buffer.
    ///
    /// The entire buffer will be consumed.
    fn decode(mut buf: impl Buf) -> Result<Self, DecodeError>
    where
        Self: Default,
    {
        let mut message = Self::default();
        Self::merge(&mut message, &mut buf).map(|_| message)
    }

    /// Decodes a length-delimited instance of the message from the buffer.
    fn decode_length_delimited(buf: impl Buf) -> Result<Self, DecodeError>
    where
        Self: Default,
    {
        let mut message = Self::default();
        message.merge_length_delimited(buf)?;
        Ok(message)
    }

    /// Decodes an instance of the message from a buffer, and merges it into `self`.
    ///
    /// The entire buffer will be consumed.
    fn merge(&mut self, mut buf: impl Buf) -> Result<(), DecodeError>
    where
        Self: Sized,
    {
        let ctx = DecodeContext::default();

        // `Buf::chunk` may expose only part of a segmented buffer. When it
        // exposes all remaining bytes, generated messages can use their
        // schema-specialized contiguous-input decoder.
        if buf.chunk().len() == buf.remaining() {
            let remaining = buf.remaining();
            let (result, consumed) = {
                let mut bytes = buf.chunk();
                let result = self.merge_raw(&mut bytes, ctx);
                (result, remaining - bytes.len())
            };
            buf.advance(consumed);
            return result;
        }

        while buf.has_remaining() {
            let (tag, wire_type) = decode_key(&mut buf)?;
            self.merge_field(tag, wire_type, &mut buf, ctx.clone())?;
        }
        Ok(())
    }

    /// Decodes a length-delimited instance of the message from buffer, and
    /// merges it into `self`.
    fn merge_length_delimited(&mut self, mut buf: impl Buf) -> Result<(), DecodeError>
    where
        Self: Sized,
    {
        message::merge(
            WireType::LengthDelimited,
            self,
            &mut buf,
            DecodeContext::default(),
        )
    }

    /// Clears the message, resetting all fields to their default.
    fn clear(&mut self);
}

impl<M> Message for Box<M>
where
    M: Message,
{
    fn encode_raw(&self, buf: &mut impl BufMut) {
        (**self).encode_raw(buf)
    }
    fn merge_field(
        &mut self,
        tag: u32,
        wire_type: WireType,
        buf: &mut impl Buf,
        ctx: DecodeContext,
    ) -> Result<(), DecodeError> {
        (**self).merge_field(tag, wire_type, buf, ctx)
    }
    fn merge_raw(&mut self, buf: &mut &[u8], ctx: DecodeContext) -> Result<(), DecodeError> {
        (**self).merge_raw(buf, ctx)
    }
    fn encoded_len(&self) -> usize {
        (**self).encoded_len()
    }
    fn clear(&mut self) {
        (**self).clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TrackingMessage {
        raw_calls: usize,
        values: Vec<u64>,
    }

    impl Message for TrackingMessage {
        fn encode_raw(&self, _buf: &mut impl BufMut) {}

        fn merge_field(
            &mut self,
            tag: u32,
            wire_type: WireType,
            buf: &mut impl Buf,
            ctx: DecodeContext,
        ) -> Result<(), DecodeError> {
            if tag == 1 {
                crate::encoding::uint64::merge_repeated(wire_type, &mut self.values, buf, ctx)
            } else {
                crate::encoding::skip_field(wire_type, tag, buf, ctx)
            }
        }

        fn merge_raw(&mut self, buf: &mut &[u8], ctx: DecodeContext) -> Result<(), DecodeError> {
            self.raw_calls += 1;
            while buf.has_remaining() {
                let (tag, wire_type) = decode_key(buf)?;
                self.merge_field(tag, wire_type, buf, ctx.clone())?;
            }
            Ok(())
        }

        fn encoded_len(&self) -> usize {
            0
        }

        fn clear(&mut self) {
            self.values.clear();
        }
    }

    #[test]
    fn contiguous_buffers_use_merge_raw() {
        let encoded = [0x08, 1, 0x08, 2];
        let mut message = TrackingMessage::default();
        message.merge(encoded.as_slice()).unwrap();
        assert_eq!(message.raw_calls, 1);
        assert_eq!(message.values, [1, 2]);
    }

    #[test]
    fn segmented_buffers_use_merge_field() {
        let first = [0x08, 1];
        let second = [0x08, 2];
        let mut encoded = first.as_slice().chain(second.as_slice());
        let mut message = TrackingMessage::default();
        message.merge(&mut encoded).unwrap();
        assert_eq!(message.raw_calls, 0);
        assert_eq!(message.values, [1, 2]);
    }

    const _MESSAGE_IS_OBJECT_SAFE: Option<&dyn Message> = None;
}
