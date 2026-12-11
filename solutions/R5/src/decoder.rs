use crate::aos::{
    AOS_PRIMARY_HEADER_LEN, FHP_IDLE, FHP_NO_PACKET_START, MPDU_HEADER_LEN,
    parse_aos_primary_header, parse_mpdu_header,
};
use crate::error::CcsdsError;
use crate::profile::CcsdsProfile;
use crate::spp::{
    SPP_PRIMARY_HEADER_LEN, SpacePacket, SpacePacketHeader, parse_space_packet_header,
};

/// Virtual Channel Frame Count is a 24-bit counter.
const FRAME_COUNT_MASK: u32 = 0x00FF_FFFF;

/// One item of decoder output. Errors are reported in stream order and do
/// not stop the decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CcsdsEvent {
    Packet(SpacePacket),
    Error(CcsdsError),
}

/// Streaming AOS / M_PDU / Space Packet decoder for one virtual channel.
///
/// All state is owned by the instance. Memory use is bounded by one AOS
/// frame plus one Space Packet of the configured maximum length.
#[derive(Debug, Clone)]
pub struct DownlinkDecoder {
    profile: CcsdsProfile,
    /// Bytes of the AOS frame currently being collected.
    frame: Vec<u8>,
    /// Bytes of the Space Packet currently being reassembled.
    partial: Vec<u8>,
    /// Header of `partial`, once its six bytes have arrived and validated.
    partial_header: Option<SpacePacketHeader>,
    /// Frame count of the last frame whose AOS and M_PDU headers were valid.
    last_frame_count: Option<u32>,
}

impl DownlinkDecoder {
    /// Creates a decoder with empty state for `profile`.
    pub fn new(profile: CcsdsProfile) -> Self {
        Self {
            profile,
            frame: Vec::new(),
            partial: Vec::new(),
            partial_header: None,
            last_frame_count: None,
        }
    }

    /// Feeds any number of stream bytes and returns the events they
    /// complete. The result for a stream does not depend on how it is split
    /// into calls.
    pub fn push(&mut self, data: &[u8]) -> Vec<CcsdsEvent> {
        let mut events = Vec::new();
        let frame_len = self.profile.frame_len();
        let mut rest = data;

        while !rest.is_empty() {
            let missing = frame_len.saturating_sub(self.frame.len());
            let (head, tail) = rest.split_at(missing.min(rest.len()));
            self.frame.extend_from_slice(head);
            rest = tail;

            if self.frame.len() >= frame_len {
                let frame = std::mem::take(&mut self.frame);
                self.process_frame(&frame, &mut events);
                // Keep the allocation for the next frame.
                self.frame = frame;
                self.frame.clear();
            }
        }
        events
    }

    /// Ends the stream. Emits one `TruncatedAtEof` if a frame or a packet
    /// was left incomplete, then clears all state.
    pub fn finish(&mut self) -> Vec<CcsdsEvent> {
        let truncated = !self.frame.is_empty() || !self.partial.is_empty();
        self.reset();
        if truncated {
            vec![CcsdsEvent::Error(CcsdsError::TruncatedAtEof)]
        } else {
            Vec::new()
        }
    }

    /// Drops buffered bytes and frame-count history without emitting events.
    pub fn reset(&mut self) {
        self.frame.clear();
        self.drop_partial();
        self.last_frame_count = None;
    }

    /// The profile this decoder was created with.
    pub fn profile(&self) -> &CcsdsProfile {
        &self.profile
    }

    /// Frame count of the last frame whose AOS and M_PDU headers were both
    /// valid, or `None` before the first such frame.
    pub fn last_frame_count(&self) -> Option<u32> {
        self.last_frame_count
    }

    /// Number of bytes currently held: the incomplete frame plus the
    /// incomplete packet.
    pub fn buffered_len(&self) -> usize {
        self.frame.len() + self.partial.len()
    }

    fn drop_partial(&mut self) {
        self.partial.clear();
        self.partial_header = None;
    }

    /// Handles one complete frame. The order of the steps is the order in
    /// which errors must be reported.
    fn process_frame(&mut self, frame: &[u8], events: &mut Vec<CcsdsEvent>) {
        // 1. AOS header. A bad one is skipped without touching any state.
        let header = match parse_aos_primary_header(frame, &self.profile) {
            Ok(header) => header,
            Err(error) => {
                events.push(CcsdsEvent::Error(error));
                return;
            }
        };

        // 2. Frame-count continuity. A partial packet cannot be trusted
        //    across a discontinuity.
        if let Some(previous) = self.last_frame_count {
            let expected = previous.wrapping_add(1) & FRAME_COUNT_MASK;
            if header.frame_count != expected {
                events.push(CcsdsEvent::Error(CcsdsError::UnexpectedFrameCount {
                    expected,
                    actual: header.frame_count,
                }));
                self.drop_partial();
            }
        }

        // 3. M_PDU header. A bad one drops the partial packet and leaves
        //    the frame-count history where it was.
        let mpdu = frame.get(AOS_PRIMARY_HEADER_LEN..).unwrap_or_default();
        let pointer = match parse_mpdu_header(mpdu, &self.profile) {
            Ok(pointer) => pointer,
            Err(error) => {
                events.push(CcsdsEvent::Error(error));
                self.drop_partial();
                return;
            }
        };

        // 4. Both headers are valid: the frame counts, whatever the packet
        //    zone turns out to hold.
        self.last_frame_count = Some(header.frame_count);

        // 5. Packet zone.
        let zone = mpdu.get(MPDU_HEADER_LEN..).unwrap_or_default();
        match pointer {
            FHP_IDLE => self.idle_zone(events),
            FHP_NO_PACKET_START => self.continuation_zone(zone, events),
            _ => {
                let (prefix, packets) = zone
                    .split_at_checked(usize::from(pointer))
                    .unwrap_or((zone, &[]));
                self.finish_previous(prefix, events);
                self.parse_packets(packets, events);
            }
        }
    }

    /// FHP = 2046: nothing in the zone belongs to any packet.
    fn idle_zone(&mut self, events: &mut Vec<CcsdsEvent>) {
        if !self.partial.is_empty() {
            events.push(CcsdsEvent::Error(CcsdsError::TruncatedPacket));
            self.drop_partial();
        }
    }

    /// FHP = 2047: the whole zone continues the partial packet, which may
    /// end exactly at the zone end but not before it.
    fn continuation_zone(&mut self, zone: &[u8], events: &mut Vec<CcsdsEvent>) {
        if self.partial.is_empty() {
            events.push(CcsdsEvent::Error(CcsdsError::UnexpectedContinuation));
            return;
        }

        let (header, body) = match self.complete_partial_header(zone) {
            Ok(Some(parts)) => parts,
            Ok(None) => {
                // Still fewer than six header bytes; keep all of them.
                self.partial.extend_from_slice(zone);
                return;
            }
            Err(error) => {
                events.push(CcsdsEvent::Error(error));
                self.drop_partial();
                return;
            }
        };

        let remaining = header.packet_len.saturating_sub(self.partial.len());
        if body.len() > remaining {
            events.push(CcsdsEvent::Error(CcsdsError::LengthMismatch {
                expected: remaining,
                actual: body.len(),
            }));
            self.drop_partial();
            return;
        }
        self.partial.extend_from_slice(body);
        if body.len() == remaining {
            self.emit_partial(&header, events);
        }
    }

    /// Ordinary FHP: `prefix` is everything before the pointer and must be
    /// exactly the rest of the partial packet. On return no partial packet
    /// is left, so parsing can start at the pointer.
    fn finish_previous(&mut self, prefix: &[u8], events: &mut Vec<CcsdsEvent>) {
        if self.partial.is_empty() {
            if !prefix.is_empty() {
                events.push(CcsdsEvent::Error(CcsdsError::UnexpectedContinuation));
            }
            return;
        }

        let (header, available) = match self.complete_partial_header(prefix) {
            Ok(Some(parts)) => parts,
            Ok(None) => {
                // The prefix cannot even complete the old header.
                events.push(CcsdsEvent::Error(CcsdsError::TruncatedPacket));
                self.drop_partial();
                return;
            }
            Err(error) => {
                events.push(CcsdsEvent::Error(error));
                self.drop_partial();
                return;
            }
        };

        let remaining = header.packet_len.saturating_sub(self.partial.len());
        if available.len() == remaining {
            self.partial.extend_from_slice(available);
            self.emit_partial(&header, events);
        } else if available.len() < remaining {
            events.push(CcsdsEvent::Error(CcsdsError::TruncatedPacket));
            self.drop_partial();
        } else {
            events.push(CcsdsEvent::Error(CcsdsError::LengthMismatch {
                expected: remaining,
                actual: available.len(),
            }));
            self.drop_partial();
        }
    }

    /// Makes sure the partial packet has a validated primary header, taking
    /// the missing header bytes from the front of `bytes`.
    ///
    /// Returns the header and the bytes that follow the consumed part, or
    /// `Ok(None)` without consuming anything when `bytes` is too short to
    /// complete the header. A completed header that fails validation is an
    /// error; the caller drops the partial packet.
    fn complete_partial_header<'a>(
        &mut self,
        bytes: &'a [u8],
    ) -> Result<Option<(SpacePacketHeader, &'a [u8])>, CcsdsError> {
        if let Some(header) = self.partial_header {
            return Ok(Some((header, bytes)));
        }
        let needed = SPP_PRIMARY_HEADER_LEN.saturating_sub(self.partial.len());
        let Some((head, rest)) = bytes.split_at_checked(needed) else {
            return Ok(None);
        };
        self.partial.extend_from_slice(head);
        let header = parse_space_packet_header(&self.partial, self.profile.max_packet_len)?;
        self.partial_header = Some(header);
        Ok(Some((header, rest)))
    }

    /// Emits the reassembled packet and clears the partial state.
    fn emit_partial(&mut self, header: &SpacePacketHeader, events: &mut Vec<CcsdsEvent>) {
        events.push(CcsdsEvent::Packet(SpacePacket::from_parts(
            header,
            &self.partial,
        )));
        self.drop_partial();
    }

    /// Parses contiguous packets from the pointer to the zone end. Called
    /// with no partial packet. An incomplete last packet is retained; a
    /// malformed one discards the rest of the zone, because its length
    /// field cannot be trusted to find the next header.
    fn parse_packets(&mut self, mut bytes: &[u8], events: &mut Vec<CcsdsEvent>) {
        while !bytes.is_empty() {
            if bytes.len() < SPP_PRIMARY_HEADER_LEN {
                self.partial.extend_from_slice(bytes);
                return;
            }
            let header = match parse_space_packet_header(bytes, self.profile.max_packet_len) {
                Ok(header) => header,
                Err(error) => {
                    events.push(CcsdsEvent::Error(error));
                    return;
                }
            };
            let Some((packet, rest)) = bytes.split_at_checked(header.packet_len) else {
                self.partial.extend_from_slice(bytes);
                self.partial_header = Some(header);
                return;
            };
            events.push(CcsdsEvent::Packet(SpacePacket::from_parts(&header, packet)));
            bytes = rest;
        }
    }
}
