//! Golden vectors copied from `fixtures/r5_vectors.json`, plus small
//! builders for scenarios the fixture does not contain. Tests do not read
//! the JSON file at runtime.

#![allow(dead_code)]

use r5_ccsds::{CcsdsError, CcsdsEvent, CcsdsProfile, DownlinkDecoder, SpacePacket};

pub struct PacketVector {
    pub name: &'static str,
    pub apid: u16,
    pub secondary_header: bool,
    pub sequence_flags: u8,
    pub sequence_count: u16,
    pub data_hex: &'static str,
    pub packet_hex: &'static str,
    pub packet_len: usize,
}

pub const PACKETS: &[PacketVector] = &[
    PacketVector {
        name: "first",
        apid: 42,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 1,
        data_hex: "616263",
        packet_hex: "002ac0010002616263",
        packet_len: 9,
    },
    PacketVector {
        name: "second",
        apid: 43,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 7,
        data_hex: "7a",
        packet_hex: "002bc00700007a",
        packet_len: 7,
    },
    PacketVector {
        name: "exact_fill",
        apid: 42,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 2,
        data_hex: "30313233343536373839",
        packet_hex: "002ac002000930313233343536373839",
        packet_len: 16,
    },
    PacketVector {
        name: "fragmented",
        apid: 100,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 258,
        data_hex: "000102030405060708090a0b0c0d0e0f10111213141516171819",
        packet_hex: "0064c1020019000102030405060708090a0b0c0d0e0f10111213141516171819",
        packet_len: 32,
    },
    PacketVector {
        name: "prefix_previous",
        apid: 100,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 259,
        data_hex: "202122232425262728292a2b2c2d",
        packet_hex: "0064c103000d202122232425262728292a2b2c2d",
        packet_len: 20,
    },
    PacketVector {
        name: "prefix_new",
        apid: 101,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count: 0,
        data_hex: "68656c6c6f21",
        packet_hex: "0065c000000568656c6c6f21",
        packet_len: 12,
    },
    PacketVector {
        name: "secondary_header_flag",
        apid: 200,
        secondary_header: true,
        sequence_flags: 0,
        sequence_count: 5,
        data_hex: "aabb",
        packet_hex: "08c800050001aabb",
        packet_len: 8,
    },
];

pub struct FrameVector {
    pub name: &'static str,
    pub frame_count: u32,
    pub first_header_pointer: u16,
    pub packet_zone_hex: &'static str,
    pub frame_hex: &'static str,
}

pub const FRAMES: &[FrameVector] = &[
    FrameVector {
        name: "two_packets",
        frame_count: 0,
        first_header_pointer: 0,
        packet_zone_hex: "002ac0010002616263002bc00700007a",
        frame_hex: "4d42000000000000002ac0010002616263002bc00700007a",
    },
    FrameVector {
        name: "exact_fill",
        frame_count: 1,
        first_header_pointer: 0,
        packet_zone_hex: "002ac002000930313233343536373839",
        frame_hex: "4d42000001000000002ac002000930313233343536373839",
    },
    FrameVector {
        name: "fragmented_first",
        frame_count: 2,
        first_header_pointer: 0,
        packet_zone_hex: "0064c102001900010203040506070809",
        frame_hex: "4d420000020000000064c102001900010203040506070809",
    },
    FrameVector {
        name: "fragmented_second",
        frame_count: 3,
        first_header_pointer: 2047,
        packet_zone_hex: "0a0b0c0d0e0f10111213141516171819",
        frame_hex: "4d420000030007ff0a0b0c0d0e0f10111213141516171819",
    },
    FrameVector {
        name: "prefix_first",
        frame_count: 4,
        first_header_pointer: 0,
        packet_zone_hex: "0064c103000d20212223242526272829",
        frame_hex: "4d420000040000000064c103000d20212223242526272829",
    },
    FrameVector {
        name: "prefix_second",
        frame_count: 5,
        first_header_pointer: 4,
        packet_zone_hex: "2a2b2c2d0065c000000568656c6c6f21",
        frame_hex: "4d420000050000042a2b2c2d0065c000000568656c6c6f21",
    },
    FrameVector {
        name: "idle",
        frame_count: 6,
        first_header_pointer: 2046,
        packet_zone_hex: "00000000000000000000000000000000",
        frame_hex: "4d420000060007fe00000000000000000000000000000000",
    },
    FrameVector {
        name: "idle_after_gap",
        frame_count: 8,
        first_header_pointer: 2046,
        packet_zone_hex: "00000000000000000000000000000000",
        frame_hex: "4d420000080007fe00000000000000000000000000000000",
    },
];

/// Expected outcome of one fixture stream.
pub enum Expected {
    Packet(&'static str),
    Error(CcsdsError),
}

pub struct StreamVector {
    pub name: &'static str,
    pub frames: &'static [&'static str],
    pub expected: &'static [Expected],
    /// Whether the scenario ends with `finish`.
    pub finish: bool,
}

pub const STREAMS: &[StreamVector] = &[
    StreamVector {
        name: "all_valid_and_chunked",
        frames: &[
            "two_packets",
            "exact_fill",
            "fragmented_first",
            "fragmented_second",
            "prefix_first",
            "prefix_second",
            "idle",
        ],
        expected: &[
            Expected::Packet("first"),
            Expected::Packet("second"),
            Expected::Packet("exact_fill"),
            Expected::Packet("fragmented"),
            Expected::Packet("prefix_previous"),
            Expected::Packet("prefix_new"),
        ],
        finish: false,
    },
    StreamVector {
        name: "gap_resets_and_continues_with_idle",
        frames: &["idle", "idle_after_gap"],
        expected: &[Expected::Error(CcsdsError::UnexpectedFrameCount {
            expected: 7,
            actual: 8,
        })],
        finish: false,
    },
    StreamVector {
        name: "unexpected_continuation_without_partial",
        frames: &["fragmented_second"],
        expected: &[Expected::Error(CcsdsError::UnexpectedContinuation)],
        finish: false,
    },
    StreamVector {
        name: "truncated_packet_at_eof",
        frames: &["fragmented_first"],
        expected: &[Expected::Error(CcsdsError::TruncatedAtEof)],
        finish: true,
    },
];

/// Chunk sizes required by the fixture and the task.
pub const CHUNK_SIZES: &[usize] = &[1, 2, 3, 7, 24, 100];

pub struct InvalidVector {
    pub name: &'static str,
    pub input_hex: &'static str,
}

pub const INVALID_AOS: &[InvalidVector] = &[
    InvalidVector {
        name: "aos_short",
        input_hex: "4d42000000000000002ac0010002616263002bc0070000",
    },
    InvalidVector {
        name: "aos_trailing",
        input_hex: "4d42000000000000002ac0010002616263002bc00700007a00",
    },
    InvalidVector {
        name: "aos_bad_version",
        input_hex: "0d42000000000000002ac0010002616263002bc00700007a",
    },
    InvalidVector {
        name: "aos_wrong_scid",
        input_hex: "4d82000000000000002ac0010002616263002bc00700007a",
    },
    InvalidVector {
        name: "aos_wrong_vcid",
        input_hex: "4d43000000000000002ac0010002616263002bc00700007a",
    },
    InvalidVector {
        name: "aos_nonzero_signaling",
        input_hex: "4d42000000010000002ac0010002616263002bc00700007a",
    },
    InvalidVector {
        name: "mpdu_pointer_out_of_range",
        input_hex: "4d42000000000011002ac0010002616263002bc00700007a",
    },
];

pub const INVALID_SPP: &[InvalidVector] = &[
    InvalidVector {
        name: "spp_short_header",
        input_hex: "002ac00100",
    },
    InvalidVector {
        name: "spp_bad_version",
        input_hex: "202ac0010002616263",
    },
    InvalidVector {
        name: "spp_length_mismatch",
        input_hex: "002ac00100026162",
    },
    InvalidVector {
        name: "spp_trailing",
        input_hex: "002ac001000261626300",
    },
];

/// Decodes a lowercase or uppercase hex string.
pub fn hex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "odd hex length: {text}");
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("valid hex"))
        .collect()
}

pub fn packet_vector(name: &str) -> &'static PacketVector {
    PACKETS
        .iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no packet vector named {name}"))
}

pub fn frame_vector(name: &str) -> &'static FrameVector {
    FRAMES
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no frame vector named {name}"))
}

pub fn invalid_vector(name: &str) -> Vec<u8> {
    let vector = INVALID_AOS
        .iter()
        .chain(INVALID_SPP)
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no invalid vector named {name}"));
    hex(vector.input_hex)
}

/// The packet a fixture vector must decode to.
pub fn expected_packet(name: &str) -> SpacePacket {
    let vector = packet_vector(name);
    SpacePacket {
        apid: vector.apid,
        secondary_header: vector.secondary_header,
        sequence_flags: vector.sequence_flags,
        sequence_count: vector.sequence_count,
        data: hex(vector.data_hex),
    }
}

pub fn packet_event(name: &str) -> CcsdsEvent {
    CcsdsEvent::Packet(expected_packet(name))
}

pub fn error_event(error: CcsdsError) -> CcsdsEvent {
    CcsdsEvent::Error(error)
}

/// Complete bytes of a fixture frame.
pub fn frame_bytes(name: &str) -> Vec<u8> {
    hex(frame_vector(name).frame_hex)
}

/// Concatenated bytes of several fixture frames.
pub fn stream_bytes(names: &[&str]) -> Vec<u8> {
    names.iter().flat_map(|name| frame_bytes(name)).collect()
}

pub fn expected_events(stream: &StreamVector) -> Vec<CcsdsEvent> {
    stream
        .expected
        .iter()
        .map(|item| match item {
            Expected::Packet(name) => packet_event(name),
            Expected::Error(error) => error_event(*error),
        })
        .collect()
}

/// Builds a telemetry Space Packet with sequence flags `11` and no
/// secondary header. `data` must not be empty.
pub fn spp(apid: u16, sequence_count: u16, data: &[u8]) -> Vec<u8> {
    assert!(!data.is_empty() && data.len() <= 65536);
    let length = u16::try_from(data.len() - 1).expect("data length fits");
    let mut packet = Vec::with_capacity(6 + data.len());
    packet.extend_from_slice(&(apid & 0x07FF).to_be_bytes());
    packet.extend_from_slice(&(0xC000 | (sequence_count & 0x3FFF)).to_be_bytes());
    packet.extend_from_slice(&length.to_be_bytes());
    packet.extend_from_slice(data);
    packet
}

/// The packet that [`spp`] with the same arguments must decode to.
pub fn spp_packet(apid: u16, sequence_count: u16, data: &[u8]) -> SpacePacket {
    SpacePacket {
        apid,
        secondary_header: false,
        sequence_flags: 3,
        sequence_count,
        data: data.to_vec(),
    }
}

/// Builds a fixture-profile AOS frame from raw M_PDU header bytes.
pub fn raw_frame(frame_count: u32, mpdu_header: [u8; 2], zone: &[u8]) -> Vec<u8> {
    assert_eq!(zone.len(), 16, "fixture profile zone is 16 bytes");
    let count = frame_count.to_be_bytes();
    let mut frame = vec![0x4d, 0x42, count[1], count[2], count[3], 0x00];
    frame.extend_from_slice(&mpdu_header);
    frame.extend_from_slice(zone);
    frame
}

/// Builds a fixture-profile AOS frame with the given First Header Pointer.
pub fn frame(frame_count: u32, first_header_pointer: u16, zone: &[u8]) -> Vec<u8> {
    assert!(first_header_pointer <= 0x07FF);
    raw_frame(frame_count, first_header_pointer.to_be_bytes(), zone)
}

/// Concatenates byte slices, for building packet zones.
pub fn concat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

pub fn decoder() -> DownlinkDecoder {
    DownlinkDecoder::new(CcsdsProfile::default())
}

/// Pushes `stream` in chunks of `chunk_size` bytes, with an empty chunk
/// before every real one, and returns the events without calling `finish`.
pub fn push_chunked(
    decoder: &mut DownlinkDecoder,
    stream: &[u8],
    chunk_size: usize,
) -> Vec<CcsdsEvent> {
    let mut events = Vec::new();
    for chunk in stream.chunks(chunk_size) {
        assert!(decoder.push(&[]).is_empty(), "empty chunk produced events");
        events.extend(decoder.push(chunk));
    }
    events
}

/// Decodes a whole stream with a fresh decoder, one `push` per frame-sized
/// chunk, without calling `finish`.
pub fn decode(stream: &[u8]) -> Vec<CcsdsEvent> {
    decoder().push(stream)
}

/// Small deterministic generator (xorshift64*), so robustness tests need no
/// external crate and always see the same bytes.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn byte(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    /// Uniform-enough value in `0..bound`.
    pub fn below(&mut self, bound: usize) -> usize {
        ((self.next_u64() >> 33) as usize) % bound.max(1)
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.byte()).collect()
    }
}
