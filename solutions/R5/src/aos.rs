use crate::error::CcsdsError;
use crate::profile::CcsdsProfile;

/// Length of the AOS transfer frame primary header.
pub const AOS_PRIMARY_HEADER_LEN: usize = 6;
/// Length of the M_PDU header that follows the AOS primary header.
pub const MPDU_HEADER_LEN: usize = 2;
/// Transfer Frame Version Number of an AOS frame (`01`).
pub const AOS_VERSION: u8 = 0b01;
/// First Header Pointer: the zone holds continuation data only.
pub const FHP_NO_PACKET_START: u16 = 0x7FF;
/// First Header Pointer: the zone holds idle data only.
pub const FHP_IDLE: u16 = 0x7FE;

/// Validated AOS transfer frame primary header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AosPrimaryHeader {
    pub version: u8,
    pub spacecraft_id: u8,
    pub virtual_channel_id: u8,
    /// 24-bit Virtual Channel Frame Count.
    pub frame_count: u32,
    pub signaling: u8,
}

/// One validated AOS frame with its M_PDU header already decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AosFrame {
    pub spacecraft_id: u8,
    pub virtual_channel_id: u8,
    /// 24-bit Virtual Channel Frame Count.
    pub frame_count: u32,
    /// 11-bit First Header Pointer, including the special values
    /// [`FHP_NO_PACKET_START`] and [`FHP_IDLE`].
    pub first_header_pointer: u16,
    pub packet_zone: Vec<u8>,
}

/// Parses and validates the six-byte AOS primary header at the start of
/// `data`. Bytes after the header are ignored.
pub fn parse_aos_primary_header(
    data: &[u8],
    profile: &CcsdsProfile,
) -> Result<AosPrimaryHeader, CcsdsError> {
    let Some(&[b0, b1, c0, c1, c2, signaling]) = data.first_chunk::<AOS_PRIMARY_HEADER_LEN>()
    else {
        return Err(CcsdsError::InvalidFrameLength {
            expected: profile.frame_len(),
            actual: data.len(),
        });
    };

    let version = b0 >> 6;
    let spacecraft_id = ((b0 & 0x3F) << 2) | (b1 >> 6);
    let virtual_channel_id = b1 & 0x3F;
    let frame_count = u32::from_be_bytes([0, c0, c1, c2]);

    if version != AOS_VERSION {
        return Err(CcsdsError::InvalidAosVersion { actual: version });
    }
    if spacecraft_id != profile.spacecraft_id {
        return Err(CcsdsError::UnexpectedSpacecraft {
            expected: profile.spacecraft_id,
            actual: spacecraft_id,
        });
    }
    if virtual_channel_id != profile.virtual_channel_id {
        return Err(CcsdsError::UnexpectedVirtualChannel {
            expected: profile.virtual_channel_id,
            actual: virtual_channel_id,
        });
    }
    if signaling != 0 {
        return Err(CcsdsError::UnsupportedSignaling { actual: signaling });
    }

    Ok(AosPrimaryHeader {
        version,
        spacecraft_id,
        virtual_channel_id,
        frame_count,
        signaling,
    })
}

/// Parses the two-byte M_PDU header at the start of `data` and returns the
/// First Header Pointer. Valid pointers are offsets inside the packet zone
/// and the two special values.
pub fn parse_mpdu_header(data: &[u8], profile: &CcsdsProfile) -> Result<u16, CcsdsError> {
    let Some(&[h0, h1]) = data.first_chunk::<MPDU_HEADER_LEN>() else {
        return Err(CcsdsError::InvalidFrameLength {
            expected: profile.frame_len(),
            actual: data.len(),
        });
    };

    let spare = h0 >> 3;
    if spare != 0 {
        return Err(CcsdsError::ReservedSpareNotZero { actual: spare });
    }

    let pointer = u16::from_be_bytes([h0 & 0x07, h1]);
    let is_special = pointer == FHP_NO_PACKET_START || pointer == FHP_IDLE;
    if !is_special && usize::from(pointer) >= profile.packet_zone_len {
        return Err(CcsdsError::InvalidFirstHeaderPointer { actual: pointer });
    }
    Ok(pointer)
}

/// Parses one complete AOS frame: exact length, primary header, then M_PDU
/// header. Space Packets inside the zone are not inspected.
pub fn parse_aos_frame(data: &[u8], profile: &CcsdsProfile) -> Result<AosFrame, CcsdsError> {
    if data.len() != profile.frame_len() {
        return Err(CcsdsError::InvalidFrameLength {
            expected: profile.frame_len(),
            actual: data.len(),
        });
    }
    let header = parse_aos_primary_header(data, profile)?;
    let (mpdu, packet_zone) = data[AOS_PRIMARY_HEADER_LEN..].split_at(MPDU_HEADER_LEN);
    let first_header_pointer = parse_mpdu_header(mpdu, profile)?;

    Ok(AosFrame {
        spacecraft_id: header.spacecraft_id,
        virtual_channel_id: header.virtual_channel_id,
        frame_count: header.frame_count,
        first_header_pointer,
        packet_zone: packet_zone.to_vec(),
    })
}
