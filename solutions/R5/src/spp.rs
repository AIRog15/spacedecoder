use crate::error::CcsdsError;
use crate::profile::MAX_PACKET_LEN;

/// Length of the Space Packet primary header.
pub const SPP_PRIMARY_HEADER_LEN: usize = 6;

/// Validated Space Packet primary header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpacePacketHeader {
    /// 11-bit Application Process Identifier, opaque to this crate.
    pub apid: u16,
    pub secondary_header: bool,
    /// 2-bit Sequence Flags, returned unchanged.
    pub sequence_flags: u8,
    /// 14-bit Packet Sequence Count, returned unchanged.
    pub sequence_count: u16,
    /// Complete packet length in bytes, primary header included
    /// (`7 + Packet Data Length`).
    pub packet_len: usize,
}

/// One complete Space Packet. `data` is the raw packet data field; a
/// secondary header, if flagged, is still part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpacePacket {
    /// 11-bit Application Process Identifier, opaque to this crate.
    pub apid: u16,
    pub secondary_header: bool,
    /// 2-bit Sequence Flags, returned unchanged.
    pub sequence_flags: u8,
    /// 14-bit Packet Sequence Count, returned unchanged.
    pub sequence_count: u16,
    pub data: Vec<u8>,
}

impl SpacePacket {
    /// Builds a packet from a validated header and the complete packet
    /// bytes. `packet` must be at least a primary header long; the caller
    /// has already checked it against `header.packet_len`.
    pub(crate) fn from_parts(header: &SpacePacketHeader, packet: &[u8]) -> Self {
        Self {
            apid: header.apid,
            secondary_header: header.secondary_header,
            sequence_flags: header.sequence_flags,
            sequence_count: header.sequence_count,
            data: packet
                .get(SPP_PRIMARY_HEADER_LEN..)
                .unwrap_or_default()
                .to_vec(),
        }
    }
}

/// Parses and validates the six-byte primary header at the start of `data`.
/// Bytes after the header are ignored. The declared length is checked
/// against `max_packet_len` here, before any caller sizes a buffer from it.
pub fn parse_space_packet_header(
    data: &[u8],
    max_packet_len: usize,
) -> Result<SpacePacketHeader, CcsdsError> {
    let Some(&[b0, b1, b2, b3, l0, l1]) = data.first_chunk::<SPP_PRIMARY_HEADER_LEN>() else {
        return Err(CcsdsError::TooShort { actual: data.len() });
    };

    let version = b0 >> 5;
    if version != 0 {
        return Err(CcsdsError::InvalidSppVersion { actual: version });
    }
    if b0 & 0x10 != 0 {
        return Err(CcsdsError::InvalidSppType);
    }

    // Packet Data Length C means C + 1 data bytes, so zero-length data
    // fields cannot be expressed and the largest packet is 65542 bytes.
    let data_len = usize::from(u16::from_be_bytes([l0, l1])) + 1;
    let packet_len = SPP_PRIMARY_HEADER_LEN + data_len;
    if packet_len > max_packet_len {
        return Err(CcsdsError::PacketTooLong {
            declared: packet_len,
            max: max_packet_len,
        });
    }

    Ok(SpacePacketHeader {
        apid: u16::from_be_bytes([b0 & 0x07, b1]),
        secondary_header: b0 & 0x08 != 0,
        sequence_flags: b2 >> 6,
        sequence_count: u16::from_be_bytes([b2 & 0x3F, b3]),
        packet_len,
    })
}

/// Parses exactly one complete Space Packet of at most [`MAX_PACKET_LEN`]
/// bytes. The input must contain the whole packet and nothing else.
pub fn parse_space_packet(data: &[u8]) -> Result<SpacePacket, CcsdsError> {
    let header = parse_space_packet_header(data, MAX_PACKET_LEN)?;
    if data.len() < header.packet_len {
        return Err(CcsdsError::LengthMismatch {
            expected: header.packet_len,
            actual: data.len(),
        });
    }
    if data.len() > header.packet_len {
        return Err(CcsdsError::TrailingBytes {
            expected: header.packet_len,
            actual: data.len(),
        });
    }
    Ok(SpacePacket::from_parts(&header, data))
}
