//! Nominal streaming behaviour: reassembly, chunking, `finish` and `reset`.

mod common;

use common::{
    CHUNK_SIZES, STREAMS, concat, decode, decoder, error_event, expected_events, frame,
    frame_bytes, packet_event, push_chunked, spp, spp_packet, stream_bytes,
};
use r5_ccsds::{CcsdsError, CcsdsEvent, CcsdsProfile, DownlinkDecoder, FHP_NO_PACKET_START};

#[test]
fn two_packets_in_one_frame_are_emitted_in_order() {
    let events = decode(&frame_bytes("two_packets"));
    assert_eq!(events, [packet_event("first"), packet_event("second")]);
}

#[test]
fn packet_exactly_filling_the_zone_is_emitted_once() {
    let mut decoder = decoder();
    let events = decoder.push(&frame_bytes("exact_fill"));
    assert_eq!(events, [packet_event("exact_fill")]);
    // Nothing is left over: no padding or trailing error, clean EOF.
    assert_eq!(decoder.buffered_len(), 0);
    assert!(decoder.finish().is_empty());
}

#[test]
fn packet_split_over_two_frames_is_emitted_after_the_second() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());
    assert_eq!(
        decoder.push(&frame_bytes("fragmented_second")),
        [packet_event("fragmented")]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn pointer_four_completes_the_old_packet_then_starts_a_new_one() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("prefix_first")).is_empty());
    assert_eq!(
        decoder.push(&frame_bytes("prefix_second")),
        [packet_event("prefix_previous"), packet_event("prefix_new")]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn idle_frames_emit_nothing_and_leave_clean_state_clean() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("idle")).is_empty());
    assert_eq!(decoder.buffered_len(), 0);
    // The idle frame still counts for continuity: 6 was seen, 7 is next.
    assert_eq!(decoder.last_frame_count(), Some(6));
    assert!(decoder.push(&frame(7, 0x7FE, &[0xFF; 16])).is_empty());
    assert!(decoder.finish().is_empty());
}

#[test]
fn continuation_without_partial_packet_is_reported() {
    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame_bytes("fragmented_second")),
        [error_event(CcsdsError::UnexpectedContinuation)]
    );
    // The zone was discarded, not kept as a packet fragment.
    assert!(decoder.finish().is_empty());
}

#[test]
fn gap_fixture_reports_expected_and_actual_counts() {
    let events = decode(&stream_bytes(&["idle", "idle_after_gap"]));
    assert_eq!(
        events,
        [error_event(CcsdsError::UnexpectedFrameCount {
            expected: 7,
            actual: 8
        })]
    );
}

#[test]
fn gap_clears_a_partial_packet() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());
    assert_eq!(decoder.buffered_len(), 16);

    // Frame 3 is lost. Frame 4 carries the tail, but it can no longer be
    // attached to the buffered head.
    let tail = common::hex(common::frame_vector("fragmented_second").packet_zone_hex);
    let events = decoder.push(&frame(4, FHP_NO_PACKET_START, &tail));
    assert_eq!(
        events,
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 3,
                actual: 4
            }),
            error_event(CcsdsError::UnexpectedContinuation),
        ]
    );
    assert_eq!(decoder.buffered_len(), 0);
    // The gap frame itself became the new reference.
    assert_eq!(decoder.last_frame_count(), Some(4));
    assert!(decoder.finish().is_empty());
}

#[test]
fn duplicate_and_backward_frame_counts_use_the_gap_path() {
    let mut decoder = decoder();
    assert_eq!(decoder.push(&frame_bytes("exact_fill")).len(), 1);

    // Same frame again: count 1 where 2 was expected. It is still decoded.
    assert_eq!(
        decoder.push(&frame_bytes("exact_fill")),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 2,
                actual: 1
            }),
            packet_event("exact_fill"),
        ]
    );
    // Count 0 after count 1.
    assert_eq!(
        decoder.push(&frame_bytes("two_packets")),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 2,
                actual: 0
            }),
            packet_event("first"),
            packet_event("second"),
        ]
    );
}

#[test]
fn frame_count_wraps_from_the_24_bit_maximum_to_zero() {
    let zone = common::hex(common::frame_vector("exact_fill").packet_zone_hex);
    let mut decoder = decoder();
    assert_eq!(decoder.push(&frame(0x00FF_FFFE, 0, &zone)).len(), 1);
    assert_eq!(decoder.push(&frame(0x00FF_FFFF, 0, &zone)).len(), 1);
    assert_eq!(
        decoder.push(&frame(0, 0, &zone)),
        [packet_event("exact_fill")]
    );
    assert_eq!(decoder.last_frame_count(), Some(0));
    assert_eq!(
        decoder.push(&frame(1, 0, &zone)),
        [packet_event("exact_fill")]
    );
}

#[test]
fn maximum_size_packet_spans_four_frames() {
    let data: Vec<u8> = (100..158).collect();
    let packet = spp(77, 1234, &data);
    assert_eq!(packet.len(), 64);

    let mut decoder = decoder();
    assert!(decoder.push(&frame(10, 0, &packet[..16])).is_empty());
    assert!(
        decoder
            .push(&frame(11, FHP_NO_PACKET_START, &packet[16..32]))
            .is_empty()
    );
    assert!(
        decoder
            .push(&frame(12, FHP_NO_PACKET_START, &packet[32..48]))
            .is_empty()
    );
    assert_eq!(decoder.buffered_len(), 48);
    assert_eq!(
        decoder.push(&frame(13, FHP_NO_PACKET_START, &packet[48..])),
        [CcsdsEvent::Packet(spp_packet(77, 1234, &data))]
    );
    assert_eq!(decoder.buffered_len(), 0);
}

#[test]
fn header_split_across_frames_is_completed_by_a_continuation_frame() {
    // Zone 1: a 13-byte packet, then only 3 of the next header's 6 bytes.
    let first = spp(1, 1, &[0x11; 7]);
    let second_data: Vec<u8> = (0..13).collect();
    let second = spp(2, 2, &second_data);
    assert_eq!((first.len(), second.len()), (13, 19));

    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame(0, 0, &concat(&[&first, &second[..3]]))),
        [CcsdsEvent::Packet(spp_packet(1, 1, &[0x11; 7]))]
    );
    assert_eq!(decoder.buffered_len(), 3);
    assert_eq!(
        decoder.push(&frame(1, FHP_NO_PACKET_START, &second[3..])),
        [CcsdsEvent::Packet(spp_packet(2, 2, &second_data))]
    );
}

#[test]
fn packet_can_start_at_the_last_byte_of_a_zone() {
    // 15 bytes of one packet, then a single header byte of the next.
    let first = spp(1, 1, &[0x22; 9]);
    let second_data: Vec<u8> = (0..10).collect();
    let second = spp(2, 2, &second_data);
    assert_eq!((first.len(), second.len()), (15, 16));

    let mut decoder = decoder();
    assert_eq!(
        decoder
            .push(&frame(0, 0, &concat(&[&first, &second[..1]])))
            .len(),
        1
    );
    // 15 more bytes complete it exactly at pointer 15; a new one-byte
    // fragment starts there and is retained.
    let third = spp(3, 3, &[0x33; 4]);
    let events = decoder.push(&frame(1, 15, &concat(&[&second[1..], &third[..1]])));
    assert_eq!(events, [CcsdsEvent::Packet(spp_packet(2, 2, &second_data))]);
    assert_eq!(decoder.buffered_len(), 1);
    assert_eq!(decoder.finish(), [error_event(CcsdsError::TruncatedAtEof)]);
}

#[test]
fn every_fixture_stream_gives_identical_events_for_every_chunking() {
    for stream in STREAMS {
        let bytes = stream_bytes(stream.frames);
        let expected = expected_events(stream);

        for &chunk_size in CHUNK_SIZES {
            let mut decoder = decoder();
            let mut events = push_chunked(&mut decoder, &bytes, chunk_size);
            if stream.finish {
                events.extend(decoder.finish());
            }
            assert_eq!(
                events, expected,
                "stream {} with {chunk_size}-byte chunks",
                stream.name
            );
        }
    }
}

#[test]
fn stream_with_errors_gives_identical_events_for_every_chunking() {
    let bad_scid = common::invalid_vector("aos_wrong_scid");
    let bad_pointer = frame(9, 17, &[0u8; 16]);
    let stream = concat(&[
        &frame_bytes("two_packets"),
        &bad_scid,
        &frame_bytes("exact_fill"),
        &frame_bytes("fragmented_first"),
        // Frame 3 is missing.
        &frame_bytes("prefix_first"),
        &bad_pointer,
        &frame_bytes("prefix_second"),
        &frame_bytes("idle"),
        // Half a frame at the end.
        &frame_bytes("idle_after_gap")[..11],
    ]);
    let expected = vec![
        packet_event("first"),
        packet_event("second"),
        error_event(CcsdsError::UnexpectedSpacecraft {
            expected: 0x35,
            actual: 0x36,
        }),
        packet_event("exact_fill"),
        error_event(CcsdsError::UnexpectedFrameCount {
            expected: 3,
            actual: 4,
        }),
        error_event(CcsdsError::UnexpectedFrameCount {
            expected: 5,
            actual: 9,
        }),
        error_event(CcsdsError::InvalidFirstHeaderPointer { actual: 17 }),
        error_event(CcsdsError::UnexpectedContinuation),
        packet_event("prefix_new"),
        error_event(CcsdsError::TruncatedAtEof),
    ];

    for chunk_size in CHUNK_SIZES.iter().copied().chain([5, 23, 25, 48, 1000]) {
        let mut decoder = decoder();
        let mut events = push_chunked(&mut decoder, &stream, chunk_size);
        events.extend(decoder.finish());
        assert_eq!(events, expected, "{chunk_size}-byte chunks");
    }
}

#[test]
fn empty_push_and_repeated_clean_finish_return_no_events() {
    let mut decoder = decoder();
    assert!(decoder.push(&[]).is_empty());
    assert!(decoder.finish().is_empty());
    assert!(decoder.finish().is_empty());

    // The same holds after real traffic that ended cleanly.
    assert_eq!(decoder.push(&frame_bytes("two_packets")).len(), 2);
    assert!(decoder.push(&[]).is_empty());
    assert!(decoder.finish().is_empty());
    assert!(decoder.finish().is_empty());
}

#[test]
fn finish_reports_a_partial_aos_header_once_and_resets() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("two_packets")[..3]).is_empty());
    assert_eq!(decoder.finish(), [error_event(CcsdsError::TruncatedAtEof)]);
    assert!(decoder.finish().is_empty());

    // The three stale bytes are gone: a whole frame decodes normally.
    assert_eq!(
        decoder.push(&frame_bytes("two_packets")),
        [packet_event("first"), packet_event("second")]
    );
}

#[test]
fn finish_reports_a_partial_packet_once_and_resets_history() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());
    assert_eq!(decoder.last_frame_count(), Some(2));
    assert_eq!(decoder.finish(), [error_event(CcsdsError::TruncatedAtEof)]);
    assert!(decoder.finish().is_empty());
    assert_eq!(decoder.last_frame_count(), None);
    assert_eq!(decoder.buffered_len(), 0);

    // A new stream starts fresh: the tail of the old packet is not
    // attached, and its frame count 3 is not compared with anything.
    assert_eq!(
        decoder.push(&frame_bytes("fragmented_second")),
        [error_event(CcsdsError::UnexpectedContinuation)]
    );
    // Frame count 0 after 3 would be a gap if history had survived finish.
    let mut decoder = DownlinkDecoder::new(CcsdsProfile::default());
    decoder.push(&frame_bytes("fragmented_second"));
    decoder.finish();
    assert_eq!(decoder.push(&frame_bytes("two_packets")).len(), 2);
}

#[test]
fn finish_with_partial_packet_and_partial_frame_emits_exactly_one_error() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());
    assert!(
        decoder
            .push(&frame_bytes("fragmented_second")[..10])
            .is_empty()
    );
    assert_eq!(decoder.buffered_len(), 16 + 10);

    assert_eq!(decoder.finish(), [error_event(CcsdsError::TruncatedAtEof)]);
    assert_eq!(decoder.buffered_len(), 0);
    assert_eq!(decoder.last_frame_count(), None);
    assert!(decoder.finish().is_empty());

    // Fresh start: any frame count is accepted, nothing stale is reused.
    assert_eq!(
        decoder.push(&frame_bytes("exact_fill")),
        [packet_event("exact_fill")]
    );
}

#[test]
fn reset_silently_drops_a_partial_frame_and_packet() {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());
    assert!(
        decoder
            .push(&frame_bytes("fragmented_second")[..10])
            .is_empty()
    );

    decoder.reset();
    assert_eq!(decoder.buffered_len(), 0);
    assert_eq!(decoder.last_frame_count(), None);
    assert!(decoder.finish().is_empty());

    // No gap error against the old history and no leftover bytes.
    assert_eq!(
        decoder.push(&frame_bytes("two_packets")),
        [packet_event("first"), packet_event("second")]
    );
}

#[test]
fn two_decoders_have_independent_buffers_and_history() {
    let mut a = decoder();
    let mut b = decoder();

    // A holds half a packet and expects frame 3; B has seen frame 6.
    assert!(a.push(&frame_bytes("fragmented_first")).is_empty());
    assert!(b.push(&frame_bytes("idle")).is_empty());

    // B does not see A's partial packet.
    let tail = common::hex(common::frame_vector("fragmented_second").packet_zone_hex);
    assert_eq!(
        b.push(&frame(7, FHP_NO_PACKET_START, &tail)),
        [error_event(CcsdsError::UnexpectedContinuation)]
    );
    // A is unaffected by what B consumed and completes its packet.
    assert_eq!(
        a.push(&frame_bytes("fragmented_second")),
        [packet_event("fragmented")]
    );
    assert_eq!(a.last_frame_count(), Some(3));
    assert_eq!(b.last_frame_count(), Some(7));

    // A clone is a snapshot, not a shared handle.
    let mut c = a.clone();
    c.reset();
    assert_eq!(a.last_frame_count(), Some(3));
}

#[test]
fn decoder_follows_a_non_default_profile() {
    let profile = CcsdsProfile {
        spacecraft_id: 0xAB,
        virtual_channel_id: 0x3F,
        packet_zone_len: 8,
        max_packet_len: 12,
    };
    let header = [0x6a, 0xff];
    let build = |count: u8, pointer: u16, zone: &[u8]| {
        assert_eq!(zone.len(), 8);
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(&[0, 0, count, 0]);
        bytes.extend_from_slice(&pointer.to_be_bytes());
        bytes.extend_from_slice(zone);
        bytes
    };

    // A 12-byte packet over two 8-byte zones, followed by 4 bytes of the next.
    let data = [1, 2, 3, 4, 5, 6];
    let packet = spp(9, 9, &data);
    let next = spp(10, 10, &[7; 6]);
    let mut decoder = DownlinkDecoder::new(profile.clone());
    assert_eq!(decoder.profile(), &profile);
    assert!(decoder.push(&build(0, 0, &packet[..8])).is_empty());
    assert_eq!(
        decoder.push(&build(1, 4, &concat(&[&packet[8..], &next[..4]]))),
        [CcsdsEvent::Packet(spp_packet(9, 9, &data))]
    );

    // The profile's own packet limit applies, not the crate default.
    let mut decoder = DownlinkDecoder::new(profile);
    let too_long = spp(9, 9, &[0; 7]);
    assert_eq!(
        decoder.push(&build(0, 0, &too_long[..8])),
        [error_event(CcsdsError::PacketTooLong {
            declared: 13,
            max: 12
        })]
    );
}
