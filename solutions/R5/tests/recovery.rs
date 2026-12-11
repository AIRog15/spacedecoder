//! Error ordering and recovery rules of the streaming decoder.

mod common;

use common::{
    concat, decoder, error_event, frame, frame_bytes, hex, invalid_vector, packet_event, raw_frame,
    spp, spp_packet,
};
use r5_ccsds::{CcsdsError, CcsdsEvent, DownlinkDecoder, FHP_IDLE, FHP_NO_PACKET_START};

const TRUNCATED: CcsdsEvent = CcsdsEvent::Error(CcsdsError::TruncatedPacket);

/// A decoder that has consumed fixture frame 4 and holds 16 of the 20 bytes
/// of `prefix_previous`: complete header, four bytes still missing.
fn decoder_needing_four_bytes() -> DownlinkDecoder {
    let mut decoder = decoder();
    assert!(decoder.push(&frame_bytes("prefix_first")).is_empty());
    assert_eq!(decoder.buffered_len(), 16);
    decoder
}

/// A decoder that has consumed frame 0 and holds only the first three
/// header bytes of `next_packet`.
fn decoder_with_three_header_bytes(next_packet: &[u8]) -> DownlinkDecoder {
    let filler = spp(1, 1, &[0x11; 7]);
    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame(0, 0, &concat(&[&filler, &next_packet[..3]]))),
        [CcsdsEvent::Packet(spp_packet(1, 1, &[0x11; 7]))]
    );
    assert_eq!(decoder.buffered_len(), 3);
    decoder
}

// --- Ordinary FHP: prefix against a partial packet with a complete header ---

#[test]
fn prefix_equal_to_remaining_completes_the_old_packet() {
    let mut decoder = decoder_needing_four_bytes();
    assert_eq!(
        decoder.push(&frame_bytes("prefix_second")),
        [packet_event("prefix_previous"), packet_event("prefix_new")]
    );
}

#[test]
fn prefix_shorter_than_remaining_is_truncation_and_old_packet_is_not_emitted() {
    let mut decoder = decoder_needing_four_bytes();
    let new_data = [1, 2, 3, 4, 5, 6, 7, 8];
    let zone = concat(&[&[0x2a, 0x2b], &spp(5, 5, &new_data)]);

    assert_eq!(
        decoder.push(&frame(5, 2, &zone)),
        [TRUNCATED, CcsdsEvent::Packet(spp_packet(5, 5, &new_data))]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn prefix_longer_than_remaining_is_length_error_and_old_packet_is_not_emitted() {
    let mut decoder = decoder_needing_four_bytes();
    let new_data = [1, 2, 3, 4];
    let zone = concat(&[&[0x2a, 0x2b, 0x2c, 0x2d, 0xee, 0xee], &spp(5, 5, &new_data)]);

    assert_eq!(
        decoder.push(&frame(5, 6, &zone)),
        [
            error_event(CcsdsError::LengthMismatch {
                expected: 4,
                actual: 6
            }),
            CcsdsEvent::Packet(spp_packet(5, 5, &new_data)),
        ]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn pointer_zero_with_a_partial_packet_is_truncation() {
    let mut decoder = decoder_needing_four_bytes();
    let zone = hex(common::frame_vector("two_packets").packet_zone_hex);
    assert_eq!(
        decoder.push(&frame(5, 0, &zone)),
        [TRUNCATED, packet_event("first"), packet_event("second")]
    );
}

#[test]
fn prefix_without_a_partial_packet_is_reported_and_parsing_starts_at_the_pointer() {
    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame_bytes("prefix_second")),
        [
            error_event(CcsdsError::UnexpectedContinuation),
            packet_event("prefix_new"),
        ]
    );
}

// --- Ordinary FHP: prefix against a partial packet with an incomplete header ---

#[test]
fn prefix_too_short_to_complete_the_old_header_is_truncation() {
    let old = spp(2, 2, &[0x22; 3]);
    let mut decoder = decoder_with_three_header_bytes(&old);

    // Three more header bytes are needed; the pointer leaves room for two.
    let new_data = [9, 8, 7, 6, 5, 4, 3, 2];
    let zone = concat(&[&old[3..5], &spp(5, 5, &new_data)]);
    assert_eq!(
        decoder.push(&frame(1, 2, &zone)),
        [TRUNCATED, CcsdsEvent::Packet(spp_packet(5, 5, &new_data))]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn prefix_completing_the_old_header_then_matching_emits_both_packets() {
    let old_data = [0x22; 3];
    let old = spp(2, 2, &old_data);
    assert_eq!(old.len(), 9);
    let mut decoder = decoder_with_three_header_bytes(&old);

    // Prefix of 6: three header bytes, then exactly the three data bytes.
    let new_data = [4, 3, 2, 1];
    let zone = concat(&[&old[3..], &spp(5, 5, &new_data)]);
    assert_eq!(
        decoder.push(&frame(1, 6, &zone)),
        [
            CcsdsEvent::Packet(spp_packet(2, 2, &old_data)),
            CcsdsEvent::Packet(spp_packet(5, 5, &new_data)),
        ]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn prefix_completing_the_old_header_then_too_short_is_truncation() {
    // Old packet is 12 bytes: after its header, six data bytes are needed.
    let old = spp(2, 2, &[0x22; 6]);
    let mut decoder = decoder_with_three_header_bytes(&old);

    // Prefix of 6 gives three header bytes and only three data bytes.
    let new_data = [4, 3, 2, 1];
    let zone = concat(&[&old[3..9], &spp(5, 5, &new_data)]);
    assert_eq!(
        decoder.push(&frame(1, 6, &zone)),
        [TRUNCATED, CcsdsEvent::Packet(spp_packet(5, 5, &new_data))]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn prefix_completing_the_old_header_then_too_long_is_length_error() {
    // Old packet is 7 bytes: after its header, one data byte is needed.
    let old = spp(2, 2, &[0x22]);
    let mut decoder = decoder_with_three_header_bytes(&old);

    // Prefix of 6 gives three header bytes and three bytes where one fits.
    let new_data = [4, 3, 2, 1];
    let zone = concat(&[&old[3..], &[0xee, 0xee], &spp(5, 5, &new_data)]);
    assert_eq!(
        decoder.push(&frame(1, 6, &zone)),
        [
            error_event(CcsdsError::LengthMismatch {
                expected: 1,
                actual: 3
            }),
            CcsdsEvent::Packet(spp_packet(5, 5, &new_data)),
        ]
    );
    assert!(decoder.finish().is_empty());
}

#[test]
fn completed_old_header_that_is_invalid_reports_its_error_and_resumes_at_the_pointer() {
    let new_data = [4, 3, 2, 1];
    let new_packet = spp(5, 5, &new_data);

    // Bad version: the first byte was buffered in the previous frame and
    // is only validated once the header is complete.
    let mut bad_version = spp(2, 2, &[0x22; 3]);
    bad_version[0] |= 0x20;
    let mut decoder = decoder_with_three_header_bytes(&bad_version);
    assert_eq!(
        decoder.push(&frame(1, 6, &concat(&[&bad_version[3..], &new_packet]))),
        [
            error_event(CcsdsError::InvalidSppVersion { actual: 1 }),
            CcsdsEvent::Packet(spp_packet(5, 5, &new_data)),
        ]
    );
    assert!(decoder.finish().is_empty());

    // Oversized: the length field arrives in the second frame.
    let old = spp(2, 2, &[0x22; 3]);
    let mut decoder = decoder_with_three_header_bytes(&old);
    let zone = concat(&[&[old[3], 0xff, 0xff, 0, 0, 0], &new_packet]);
    assert_eq!(
        decoder.push(&frame(1, 6, &zone)),
        [
            error_event(CcsdsError::PacketTooLong {
                declared: 65542,
                max: 64
            }),
            CcsdsEvent::Packet(spp_packet(5, 5, &new_data)),
        ]
    );
    assert!(decoder.finish().is_empty());
}

// --- FHP = 2047 and FHP = 2046 against a partial packet ---

#[test]
fn continuation_zone_longer_than_the_packet_needs_is_length_error() {
    let mut decoder = decoder_needing_four_bytes();
    // Four bytes would complete the packet, but 2047 promises that all
    // sixteen belong to it.
    let zone = hex(common::frame_vector("prefix_second").packet_zone_hex);
    assert_eq!(
        decoder.push(&frame(5, FHP_NO_PACKET_START, &zone)),
        [error_event(CcsdsError::LengthMismatch {
            expected: 4,
            actual: 16
        })]
    );
    assert_eq!(decoder.buffered_len(), 0);
    assert!(decoder.finish().is_empty());
}

#[test]
fn continuation_zone_completing_a_split_header_validates_it() {
    // Header completes to a 7-byte packet, so 13 zone bytes are too many.
    let short = spp(2, 2, &[0x22]);
    let mut decoder = decoder_with_three_header_bytes(&short);
    let zone = concat(&[&short[3..], &[0u8; 12]]);
    assert_eq!(
        decoder.push(&frame(1, FHP_NO_PACKET_START, &zone)),
        [error_event(CcsdsError::LengthMismatch {
            expected: 1,
            actual: 13
        })]
    );
    assert!(decoder.finish().is_empty());

    // Header completes to an oversized packet: rejected, nothing buffered.
    let old = spp(2, 2, &[0x22; 3]);
    let mut decoder = decoder_with_three_header_bytes(&old);
    let zone = concat(&[&[old[3], 0x00, 0x3a], &[0u8; 13]]);
    assert_eq!(
        decoder.push(&frame(1, FHP_NO_PACKET_START, &zone)),
        [error_event(CcsdsError::PacketTooLong {
            declared: 65,
            max: 64
        })]
    );
    assert_eq!(decoder.buffered_len(), 0);
    assert!(decoder.finish().is_empty());
}

#[test]
fn idle_frame_discards_a_partial_packet_with_an_error() {
    let mut decoder = decoder_needing_four_bytes();
    assert_eq!(decoder.push(&frame(5, FHP_IDLE, &[0u8; 16])), [TRUNCATED]);
    assert_eq!(decoder.buffered_len(), 0);

    // The old packet is gone for good: its tail is now unexpected.
    assert_eq!(
        decoder.push(&frame_bytes("idle")),
        [],
        "second idle frame on clean state is silent"
    );
    assert!(decoder.finish().is_empty());
}

// --- Frame count history and invalid headers ---

#[test]
fn invalid_pointer_frame_does_not_advance_history_and_drops_the_partial_packet() {
    // Count 0 starts a 32-byte packet.
    let head = hex(common::frame_vector("fragmented_first").packet_zone_hex);
    let tail = hex(common::frame_vector("fragmented_second").packet_zone_hex);
    let mut decoder = decoder();
    assert!(decoder.push(&frame(0, 0, &head)).is_empty());
    assert_eq!(decoder.buffered_len(), 16);

    // Count 1 is the expected count, so the only event is the FHP error.
    assert_eq!(
        decoder.push(&frame(1, 17, &tail)),
        [error_event(CcsdsError::InvalidFirstHeaderPointer {
            actual: 17
        })]
    );
    assert_eq!(decoder.last_frame_count(), Some(0), "history unchanged");
    assert_eq!(decoder.buffered_len(), 0, "partial packet dropped");

    // Count 2 is compared against 0: expected 1. The partial packet did
    // not survive, so its tail is an unexpected continuation.
    assert_eq!(
        decoder.push(&frame(2, FHP_NO_PACKET_START, &tail)),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 1,
                actual: 2
            }),
            error_event(CcsdsError::UnexpectedContinuation),
        ]
    );
    assert_eq!(decoder.last_frame_count(), Some(2));
}

#[test]
fn frame_after_an_invalid_pointer_frame_is_still_decoded() {
    let packets = hex(common::frame_vector("two_packets").packet_zone_hex);
    let mut decoder = decoder();
    assert_eq!(decoder.push(&frame(0, 0, &packets)).len(), 2);
    assert_eq!(decoder.push(&frame(1, 16, &packets)).len(), 1);
    assert_eq!(
        decoder.push(&frame(2, 0, &packets)),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 1,
                actual: 2
            }),
            packet_event("first"),
            packet_event("second"),
        ]
    );
}

#[test]
fn gap_and_invalid_pointer_in_one_frame_emit_gap_first_and_keep_history() {
    let packets = hex(common::frame_vector("two_packets").packet_zone_hex);
    let mut decoder = decoder_needing_four_bytes();
    assert_eq!(decoder.last_frame_count(), Some(4));

    assert_eq!(
        decoder.push(&frame(9, 17, &packets)),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 5,
                actual: 9
            }),
            error_event(CcsdsError::InvalidFirstHeaderPointer { actual: 17 }),
        ]
    );
    assert_eq!(decoder.last_frame_count(), Some(4), "history unchanged");
    assert_eq!(decoder.buffered_len(), 0);

    // Count 5 is therefore still the expected one.
    assert_eq!(
        decoder.push(&frame(5, 0, &packets)),
        [packet_event("first"), packet_event("second")]
    );
}

#[test]
fn reserved_spare_error_follows_the_same_rules_as_an_invalid_pointer() {
    let packets = hex(common::frame_vector("two_packets").packet_zone_hex);
    let mut decoder = decoder_needing_four_bytes();

    // Gap first, then the M_PDU error; the pointer bits would be valid.
    assert_eq!(
        decoder.push(&raw_frame(7, [0x80, 0x00], &packets)),
        [
            error_event(CcsdsError::UnexpectedFrameCount {
                expected: 5,
                actual: 7
            }),
            error_event(CcsdsError::ReservedSpareNotZero { actual: 0x10 }),
        ]
    );
    assert_eq!(decoder.last_frame_count(), Some(4));
    assert_eq!(decoder.buffered_len(), 0);

    // Without a gap the spare error alone still drops the partial packet.
    let mut decoder = decoder_needing_four_bytes();
    assert_eq!(
        decoder.push(&raw_frame(5, [0x08, 0x04], &packets)),
        [error_event(CcsdsError::ReservedSpareNotZero { actual: 1 })]
    );
    assert_eq!(decoder.buffered_len(), 0);
    assert!(decoder.finish().is_empty());
}

#[test]
fn invalid_aos_header_changes_neither_history_nor_the_partial_packet() {
    let cases = [
        (
            "aos_bad_version",
            CcsdsError::InvalidAosVersion { actual: 0 },
        ),
        (
            "aos_wrong_scid",
            CcsdsError::UnexpectedSpacecraft {
                expected: 0x35,
                actual: 0x36,
            },
        ),
        (
            "aos_wrong_vcid",
            CcsdsError::UnexpectedVirtualChannel {
                expected: 0x02,
                actual: 0x03,
            },
        ),
        (
            "aos_nonzero_signaling",
            CcsdsError::UnsupportedSignaling { actual: 0x01 },
        ),
    ];
    for (name, error) in cases {
        let mut decoder = decoder();
        assert!(decoder.push(&frame_bytes("fragmented_first")).is_empty());

        // The bad frame carries frame count 0, far from the expected 3.
        // Only its own AOS error is reported: no gap check runs.
        assert_eq!(
            decoder.push(&invalid_vector(name)),
            [error_event(error)],
            "{name}"
        );
        assert_eq!(decoder.last_frame_count(), Some(2), "{name}");
        assert_eq!(decoder.buffered_len(), 16, "{name}");

        // Frame 3 still continues the packet started in frame 2.
        assert_eq!(
            decoder.push(&frame_bytes("fragmented_second")),
            [packet_event("fragmented")],
            "{name}"
        );
    }
}

#[test]
fn invalid_aos_header_as_first_frame_leaves_history_empty() {
    let mut decoder = decoder();
    assert_eq!(decoder.push(&invalid_vector("aos_wrong_vcid")).len(), 1);
    assert_eq!(decoder.last_frame_count(), None);
    // Any count is accepted next, as for a fresh decoder.
    assert_eq!(
        decoder.push(&frame_bytes("prefix_first")),
        [],
        "first valid frame is never a gap"
    );
    assert_eq!(decoder.last_frame_count(), Some(4));
}

// --- Malformed Space Packets inside a valid frame ---

#[test]
fn malformed_packet_discards_the_rest_of_the_zone_without_rescanning() {
    // A valid packet, then a telecommand header, then bytes that happen to
    // look like a valid 7-byte packet. They must not be picked up.
    let good = spp(1, 1, &[0xaa, 0xbb, 0xcc]);
    let decoy = hex(common::packet_vector("second").packet_hex);
    let zone = concat(&[&good, &[0x10], &decoy[..6]]);
    assert_eq!(zone.len(), 16);

    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame(0, 0, &zone)),
        [
            CcsdsEvent::Packet(spp_packet(1, 1, &[0xaa, 0xbb, 0xcc])),
            error_event(CcsdsError::InvalidSppType),
        ]
    );
    assert_eq!(decoder.buffered_len(), 0);

    // The SPP error did not roll back history: count 1 is not a gap, and
    // the next frame decodes normally.
    assert_eq!(decoder.last_frame_count(), Some(0));
    assert_eq!(
        decoder.push(&frame_bytes("exact_fill")),
        [packet_event("exact_fill")]
    );
}

#[test]
fn oversized_packet_in_a_stream_is_rejected_without_buffering() {
    // Header declares 65 bytes; the zone holds its first 16.
    let oversized = spp(3, 3, &[0x77; 59]);
    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame(0, 0, &oversized[..16])),
        [error_event(CcsdsError::PacketTooLong {
            declared: 65,
            max: 64
        })]
    );
    assert_eq!(decoder.buffered_len(), 0);

    // Its would-be continuation is not attached to anything.
    assert_eq!(
        decoder.push(&frame(1, FHP_NO_PACKET_START, &oversized[16..32])),
        [error_event(CcsdsError::UnexpectedContinuation)]
    );
    assert_eq!(
        decoder.push(&frame(
            2,
            0,
            &hex(common::frame_vector("two_packets").packet_zone_hex)
        )),
        [packet_event("first"), packet_event("second")]
    );
}

#[test]
fn bad_version_packet_at_the_pointer_does_not_block_later_frames() {
    let mut zone = hex(common::frame_vector("exact_fill").packet_zone_hex);
    zone[0] = 0xe0;
    let mut decoder = decoder();
    assert_eq!(
        decoder.push(&frame(0, 0, &zone)),
        [error_event(CcsdsError::InvalidSppVersion { actual: 7 })]
    );
    assert_eq!(
        decoder.push(&frame_bytes("exact_fill")),
        [packet_event("exact_fill")]
    );
    assert!(decoder.finish().is_empty());
}
