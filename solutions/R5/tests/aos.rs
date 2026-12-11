//! One-shot AOS frame and M_PDU header parsing.

mod common;

use common::{FRAMES, frame, frame_bytes, hex, invalid_vector, raw_frame};
use r5_ccsds::{
    AOS_VERSION, CcsdsError, CcsdsProfile, FHP_IDLE, FHP_NO_PACKET_START, parse_aos_frame,
    parse_aos_primary_header,
};

fn profile() -> CcsdsProfile {
    CcsdsProfile::default()
}

#[test]
fn default_profile_is_the_fixture_profile() {
    let profile = profile();
    assert_eq!(profile.spacecraft_id, 0x35);
    assert_eq!(profile.virtual_channel_id, 0x02);
    assert_eq!(profile.packet_zone_len, 16);
    assert_eq!(profile.max_packet_len, 64);
    assert_eq!(profile.frame_len(), 24);
}

#[test]
fn every_frame_vector_parses_to_exact_fields() {
    for vector in FRAMES {
        let parsed = parse_aos_frame(&hex(vector.frame_hex), &profile())
            .unwrap_or_else(|e| panic!("{}: {e}", vector.name));
        assert_eq!(parsed.spacecraft_id, 0x35, "{}", vector.name);
        assert_eq!(parsed.virtual_channel_id, 0x02, "{}", vector.name);
        assert_eq!(parsed.frame_count, vector.frame_count, "{}", vector.name);
        assert_eq!(
            parsed.first_header_pointer, vector.first_header_pointer,
            "{}",
            vector.name
        );
        assert_eq!(
            parsed.packet_zone,
            hex(vector.packet_zone_hex),
            "{}",
            vector.name
        );
    }
}

#[test]
fn primary_header_for_frame_count_zero_matches_the_documented_bytes() {
    let header = parse_aos_primary_header(&hex("4d4200000000"), &profile()).unwrap();
    assert_eq!(header.version, AOS_VERSION);
    assert_eq!(header.spacecraft_id, 0x35);
    assert_eq!(header.virtual_channel_id, 0x02);
    assert_eq!(header.frame_count, 0);
    assert_eq!(header.signaling, 0);
}

#[test]
fn frame_count_is_a_24_bit_big_endian_value() {
    let zone = [0u8; 16];
    for count in [1, 0x0000_0100, 0x0001_0000, 0x0012_3456, 0x00FF_FFFF] {
        let parsed = parse_aos_frame(&frame(count, FHP_IDLE, &zone), &profile()).unwrap();
        assert_eq!(parsed.frame_count, count);
    }
}

#[test]
fn invalid_aos_vectors_return_their_error_category() {
    let cases = [
        (
            "aos_short",
            CcsdsError::InvalidFrameLength {
                expected: 24,
                actual: 23,
            },
        ),
        (
            "aos_trailing",
            CcsdsError::InvalidFrameLength {
                expected: 24,
                actual: 25,
            },
        ),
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
        (
            "mpdu_pointer_out_of_range",
            CcsdsError::InvalidFirstHeaderPointer { actual: 17 },
        ),
    ];
    assert_eq!(cases.len(), common::INVALID_AOS.len());
    for (name, error) in cases {
        assert_eq!(
            parse_aos_frame(&invalid_vector(name), &profile()),
            Err(error),
            "{name}"
        );
    }
}

#[test]
fn reserved_spare_bits_must_be_zero() {
    let zone = hex("002ac0010002616263002bc00700007a");
    for bit in 0..5u8 {
        let spare = 1 << bit;
        let bytes = raw_frame(0, [spare << 3, 0x00], &zone);
        assert_eq!(
            parse_aos_frame(&bytes, &profile()),
            Err(CcsdsError::ReservedSpareNotZero { actual: spare })
        );
    }
    // Spare bits are checked even when the pointer bits are a special value.
    assert_eq!(
        parse_aos_frame(&raw_frame(0, [0x0f, 0xff], &zone), &profile()),
        Err(CcsdsError::ReservedSpareNotZero { actual: 1 })
    );
}

#[test]
fn first_header_pointer_accepts_only_zone_offsets_and_special_values() {
    let zone = [0u8; 16];
    for pointer in 0..=0x07FFu16 {
        let result = parse_aos_frame(&frame(0, pointer, &zone), &profile());
        let valid = pointer < 16 || pointer == FHP_IDLE || pointer == FHP_NO_PACKET_START;
        if valid {
            assert_eq!(result.unwrap().first_header_pointer, pointer);
        } else {
            assert_eq!(
                result,
                Err(CcsdsError::InvalidFirstHeaderPointer { actual: pointer })
            );
        }
    }
}

#[test]
fn every_truncated_prefix_of_every_frame_is_an_error_not_a_panic() {
    for vector in FRAMES {
        let bytes = hex(vector.frame_hex);
        for len in 0..bytes.len() {
            assert_eq!(
                parse_aos_frame(&bytes[..len], &profile()),
                Err(CcsdsError::InvalidFrameLength {
                    expected: 24,
                    actual: len
                }),
                "{} cut to {len} bytes",
                vector.name
            );
        }
    }
}

#[test]
fn identifiers_and_zone_length_come_from_the_profile() {
    let other = CcsdsProfile {
        spacecraft_id: 0xAB,
        virtual_channel_id: 0x3F,
        packet_zone_len: 4,
        max_packet_len: 64,
    };
    // Version 01, SCID 0xAB, VCID 0x3F -> 0b01_10101011_111111.
    let bytes = hex("6aff00000700000311223344");
    let parsed = parse_aos_frame(&bytes, &other).unwrap();
    assert_eq!(parsed.spacecraft_id, 0xAB);
    assert_eq!(parsed.virtual_channel_id, 0x3F);
    assert_eq!(parsed.frame_count, 7);
    assert_eq!(parsed.first_header_pointer, 3);
    assert_eq!(parsed.packet_zone, [0x11, 0x22, 0x33, 0x44]);

    // The pointer range follows the zone length of the profile in use.
    let mut out_of_zone = bytes.clone();
    out_of_zone[7] = 4;
    assert_eq!(
        parse_aos_frame(&out_of_zone, &other),
        Err(CcsdsError::InvalidFirstHeaderPointer { actual: 4 })
    );

    // A fixture frame is foreign to this profile and the other way round.
    assert_eq!(
        parse_aos_frame(&frame_bytes("two_packets"), &other),
        Err(CcsdsError::InvalidFrameLength {
            expected: 12,
            actual: 24
        })
    );
    assert_eq!(
        parse_aos_primary_header(&bytes, &profile()),
        Err(CcsdsError::UnexpectedSpacecraft {
            expected: 0x35,
            actual: 0xAB
        })
    );
}
