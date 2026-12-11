//! Bounded decoder for a small CCSDS downlink stack:
//! AOS transfer frame -> M_PDU -> Space Packet.
//!
//! The crate works on bytes that are already channel-decoded. It has three
//! layers, each usable on its own:
//!
//! * [`parse_aos_frame`] validates one complete AOS transfer frame,
//! * [`parse_space_packet`] validates one complete Space Packet,
//! * [`DownlinkDecoder`] reassembles Space Packets from a byte stream of
//!   AOS frames delivered in arbitrary chunks.
//!
//! ```
//! use r5_ccsds::{CcsdsEvent, CcsdsProfile, DownlinkDecoder};
//!
//! // AOS header (frame count 0), M_PDU header (FHP = 0), two packets.
//! let frame = [
//!     0x4d, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
//!     0x00, 0x2a, 0xc0, 0x01, 0x00, 0x02, 0x61, 0x62, 0x63, //
//!     0x00, 0x2b, 0xc0, 0x07, 0x00, 0x00, 0x7a,
//! ];
//!
//! let mut decoder = DownlinkDecoder::new(CcsdsProfile::default());
//! let mut events = decoder.push(&frame[..10]);
//! events.extend(decoder.push(&frame[10..]));
//! events.extend(decoder.finish());
//!
//! assert_eq!(events.len(), 2);
//! assert!(matches!(&events[0], CcsdsEvent::Packet(p) if p.apid == 42 && p.data == b"abc"));
//! assert!(matches!(&events[1], CcsdsEvent::Packet(p) if p.apid == 43 && p.data == b"z"));
//! ```

#![forbid(unsafe_code)]

mod aos;
mod decoder;
mod error;
mod profile;
mod spp;

pub use aos::{
    AOS_PRIMARY_HEADER_LEN, AOS_VERSION, AosFrame, AosPrimaryHeader, FHP_IDLE, FHP_NO_PACKET_START,
    MPDU_HEADER_LEN, parse_aos_frame, parse_aos_primary_header, parse_mpdu_header,
};
pub use decoder::{CcsdsEvent, DownlinkDecoder};
pub use error::CcsdsError;
pub use profile::{CcsdsProfile, MAX_PACKET_LEN};
pub use spp::{
    SPP_PRIMARY_HEADER_LEN, SpacePacket, SpacePacketHeader, parse_space_packet,
    parse_space_packet_header,
};
