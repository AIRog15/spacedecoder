//! No panics and no unbounded state, whatever the input.

mod common;

use common::{FRAMES, PACKETS, Rng, decoder, error_event, frame, hex, raw_frame, stream_bytes};
use r5_ccsds::{
    CcsdsError, CcsdsEvent, CcsdsProfile, DownlinkDecoder, MAX_PACKET_LEN, parse_aos_frame,
    parse_space_packet,
};

/// One AOS frame plus one maximum-size Space Packet.
const STATE_LIMIT: usize = 24 + MAX_PACKET_LEN;

fn assert_events_are_bounded(events: &[CcsdsEvent]) {
    for event in events {
        if let CcsdsEvent::Packet(packet) = event {
            assert!(!packet.data.is_empty());
            assert!(packet.data.len() <= MAX_PACKET_LEN - 6);
            assert!(packet.apid <= 0x07FF);
            assert!(packet.sequence_flags <= 3);
            assert!(packet.sequence_count <= 0x3FFF);
        }
    }
}

/// Pushes `stream` in pseudo-random chunk sizes, checking the state bound
/// after every call, and returns all events including those of `finish`.
fn decode_in_random_chunks(stream: &[u8], rng: &mut Rng) -> Vec<CcsdsEvent> {
    let mut decoder = decoder();
    let mut events = Vec::new();
    let mut rest = stream;
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at((rng.below(70)).min(rest.len()));
        events.extend(decoder.push(chunk));
        assert!(decoder.buffered_len() <= STATE_LIMIT);
        rest = tail;
    }
    events.extend(decoder.finish());
    assert_eq!(decoder.buffered_len(), 0);
    events
}

/// Frames with valid AOS headers and adversarial contents: mostly
/// consecutive counts, every kind of pointer, zones seeded with plausible
/// packet headers so that reassembly paths are actually reached.
fn hostile_stream(rng: &mut Rng, frames: usize) -> Vec<u8> {
    let mut stream = Vec::with_capacity(frames * 24);
    let mut count = 0x00FF_FFF0u32;
    for _ in 0..frames {
        count = match rng.below(12) {
            0 => rng.next_u64() as u32 & 0x00FF_FFFF,
            1 => count,
            _ => (count + 1) & 0x00FF_FFFF,
        };

        let pointer = match rng.below(10) {
            0 => 0x07FF,
            1 => 0x07FE,
            2 => 16 + rng.below(2000) as u16,
            _ => rng.below(16) as u16,
        };

        let mut zone = rng.bytes(16);
        let start = usize::from(pointer);
        if start < 16 && rng.below(5) != 0 {
            // Version 0, telemetry, short length: a believable header
            // where the pointer says one is, so packets really get parsed.
            zone[start] &= 0x0F;
            if start + 5 < 16 {
                zone[start + 4] = 0;
                zone[start + 5] = if rng.below(8) == 0 {
                    rng.byte()
                } else {
                    rng.below(24) as u8
                };
            }
        }
        let mut mpdu = pointer.to_be_bytes();
        if rng.below(25) == 0 {
            mpdu[0] |= 0x08 << rng.below(5);
        }

        let mut bytes = raw_frame(count, mpdu, &zone);
        if rng.below(30) == 0 {
            // Corrupt one AOS header byte.
            let index = [0, 1, 5][rng.below(3)];
            bytes[index] ^= 1 << rng.below(8);
        }
        stream.extend_from_slice(&bytes);
    }
    stream
}

#[test]
fn ten_thousand_random_bytes_cause_no_panic_and_no_growth() {
    let mut rng = Rng::new(0x5EED_CC5D_5000_0001);
    let stream = rng.bytes(10_007);

    let events = decode_in_random_chunks(&stream, &mut rng);
    assert_events_are_bounded(&events);

    // 10_007 bytes are 416 whole frames and a 23-byte remainder.
    assert_eq!(
        events.last(),
        Some(&error_event(CcsdsError::TruncatedAtEof))
    );
    // Each frame can report at most a gap, one prefix outcome and then a
    // handful of packets or one packet error.
    assert!(events.len() <= 417 * 5);
}

#[test]
fn hostile_frames_cause_no_panic_and_no_growth() {
    for seed in 1..=20u64 {
        let mut rng = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let stream = hostile_stream(&mut rng, 500);
        assert!(stream.len() >= 10_000);

        let events = decode_in_random_chunks(&stream, &mut rng);
        assert_events_are_bounded(&events);

        // The generator must really exercise reassembly, not only errors.
        let packets = events
            .iter()
            .filter(|e| matches!(e, CcsdsEvent::Packet(_)))
            .count();
        assert!(packets > 20, "seed {seed}: only {packets} packets");
    }
}

#[test]
fn hostile_frames_decode_identically_for_every_chunking() {
    let mut rng = Rng::new(0x0DDB_A110);
    let stream = hostile_stream(&mut rng, 400);

    let mut reference_decoder = decoder();
    let mut reference = reference_decoder.push(&stream);
    reference.extend(reference_decoder.finish());

    for chunk_size in [1, 2, 3, 7, 24, 100, 4096] {
        let mut decoder = decoder();
        let mut events = common::push_chunked(&mut decoder, &stream, chunk_size);
        events.extend(decoder.finish());
        assert_eq!(events, reference, "{chunk_size}-byte chunks");
    }
    for _ in 0..10 {
        assert_eq!(decode_in_random_chunks(&stream, &mut rng), reference);
    }
}

#[test]
fn every_truncated_prefix_of_every_frame_is_handled_by_the_decoder() {
    for vector in FRAMES {
        let bytes = hex(vector.frame_hex);
        for len in 0..bytes.len() {
            let mut decoder = decoder();
            assert!(
                decoder.push(&bytes[..len]).is_empty(),
                "{} cut to {len} bytes",
                vector.name
            );
            let expected: &[CcsdsEvent] = if len == 0 {
                &[]
            } else {
                &[error_event(CcsdsError::TruncatedAtEof)]
            };
            assert_eq!(decoder.finish(), expected, "{} cut to {len}", vector.name);
        }
    }
}

#[test]
fn every_truncated_prefix_of_the_valid_stream_is_handled_by_the_decoder() {
    let stream = stream_bytes(common::STREAMS[0].frames);
    let mut full_decoder = decoder();
    let full = full_decoder.push(&stream);

    for len in 0..=stream.len() {
        let mut decoder = decoder();
        let mut events = decoder.push(&stream[..len]);
        let packets = events.len();
        events.extend(decoder.finish());

        // A prefix yields a prefix of the packets, then at most one error.
        assert_eq!(events[..packets], full[..packets], "cut to {len}");
        assert!(events.len() <= packets + 1, "cut to {len}");
        if !len.is_multiple_of(24) {
            assert_eq!(
                events.last(),
                Some(&error_event(CcsdsError::TruncatedAtEof)),
                "cut to {len}"
            );
        }
    }
}

#[test]
fn every_truncated_packet_inside_a_frame_is_handled_by_the_decoder() {
    // Each packet vector cut short, padded to a zone with a following
    // idle frame: the decoder must report the cut, never panic or emit it.
    for vector in PACKETS {
        let packet = hex(vector.packet_hex);
        for len in 1..packet.len().min(16) {
            let mut zone = packet[..len].to_vec();
            zone.resize(16, 0);

            // The cut packet is followed by zero bytes, which parse as
            // 7-byte packets with APID 0 or leave a partial tail. No
            // outcome may be the original packet.
            let mut decoder = decoder();
            let mut events = decoder.push(&frame(0, 0, &zone));
            events.extend(decoder.push(&frame(1, 0x07FE, &[0; 16])));
            events.extend(decoder.finish());

            let original = common::expected_packet(vector.name);
            assert!(
                !events.contains(&CcsdsEvent::Packet(original)),
                "{} cut to {len} bytes",
                vector.name
            );
            assert_events_are_bounded(&events);
        }
    }
}

#[test]
fn one_shot_parsers_never_panic_on_random_slices() {
    let mut rng = Rng::new(0xC0FF_EE00_1234_5678);
    let profile = CcsdsProfile::default();
    for _ in 0..5_000 {
        let len = rng.below(80);
        let mut bytes = rng.bytes(len);
        if rng.below(2) == 0 && len >= 2 {
            bytes[0] = 0x4d;
            bytes[1] = 0x42;
        }
        if let Ok(frame) = parse_aos_frame(&bytes, &profile) {
            assert_eq!(frame.packet_zone.len(), 16);
            assert!(frame.frame_count <= 0x00FF_FFFF);
        }
        if let Some(first) = bytes.first_mut() {
            *first &= 0x0F;
        }
        if let Ok(packet) = parse_space_packet(&bytes) {
            assert_eq!(packet.data.len() + 6, bytes.len());
        }
    }
}

#[test]
fn degenerate_profiles_do_not_panic() {
    let mut rng = Rng::new(42);
    let stream = rng.bytes(2_000);
    for (packet_zone_len, max_packet_len) in [(0, 64), (1, 64), (5, 0), (16, 6), (3000, 70_000)] {
        let profile = CcsdsProfile {
            packet_zone_len,
            max_packet_len,
            ..CcsdsProfile::default()
        };
        let frame_len = profile.frame_len();
        let mut decoder = DownlinkDecoder::new(profile);
        for chunk in stream.chunks(37) {
            decoder.push(chunk);
            assert!(decoder.buffered_len() <= frame_len + max_packet_len.min(65_542));
        }
        // Valid AOS header bytes followed by noise, to get past step one.
        let mut valid = hex("4d4200000000");
        valid.extend(rng.bytes(4_000));
        decoder.push(&valid);
        decoder.finish();
        assert_eq!(decoder.buffered_len(), 0);
    }
}
