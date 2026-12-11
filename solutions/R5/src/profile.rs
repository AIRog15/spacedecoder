use crate::aos::{AOS_PRIMARY_HEADER_LEN, MPDU_HEADER_LEN};

/// Largest complete Space Packet (primary header included) accepted by the
/// one-shot parser and by the default profile.
pub const MAX_PACKET_LEN: usize = 64;

/// Mission parameters of one virtual channel. Nothing else in the crate
/// hardcodes these values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcsdsProfile {
    /// Expected 8-bit Spacecraft Identifier.
    pub spacecraft_id: u8,
    /// Expected 6-bit Virtual Channel Identifier.
    pub virtual_channel_id: u8,
    /// Length of the M_PDU packet zone in bytes.
    pub packet_zone_len: usize,
    /// Largest complete Space Packet the streaming decoder reassembles.
    pub max_packet_len: usize,
}

impl CcsdsProfile {
    /// Length of one complete AOS frame: primary header, M_PDU header and
    /// packet zone.
    pub fn frame_len(&self) -> usize {
        (AOS_PRIMARY_HEADER_LEN + MPDU_HEADER_LEN).saturating_add(self.packet_zone_len)
    }
}

impl Default for CcsdsProfile {
    /// Returns the R5 synthetic fixture profile. It is not a PW-Sat3
    /// production profile.
    fn default() -> Self {
        Self {
            spacecraft_id: 0x35,
            virtual_channel_id: 0x02,
            packet_zone_len: 16,
            max_packet_len: MAX_PACKET_LEN,
        }
    }
}
