//! One-shot Space Packet parsing.

mod common;

use common::{PACKETS, expected_packet, hex, invalid_vector, packet_vector, spp};
use r5_ccsds::{CcsdsError, MAX_PACKET_LEN, parse_space_packet, parse_space_packet_header};

#[test]
fn every_packet_vector_parses_to_exact_fields() {
    for vector in PACKETS {
        let bytes = hex(vector.packet_hex);
        assert_eq!(bytes.len(), vector.packet_len, "{}", vector.name);

        let packet = parse_space_packet(&bytes).unwrap_or_else(|e| panic!("{}: {e}", vector.name));
        assert_eq!(packet.apid, vector.apid, "{}", vector.name);
        assert_eq!(
            packet.secondary_header, vector.secondary_header,
            "{}",
            vector.name
        );
        assert_eq!(
            packet.sequence_flags, vector.sequence_flags,
            "{}",
            vector.name
        );
        assert_eq!(
            packet.sequence_count, vector.sequence_count,
            "{}",
            vector.name
        );
        assert_eq!(packet.data, hex(vector.data_hex), "{}", vector.name);
        assert_eq!(packet, expected_packet(vector.name));
    }
}

#[test]
fn secondary_header_flag_is_preserved_and_data_stays_raw() {
    let bytes = hex(packet_vector("secondary_header_flag").packet_hex);
    let packet = parse_space_packet(&bytes).unwrap();

    assert!(packet.secondary_header);
    // The would-be secondary header bytes are still the start of `data`.
    assert_eq!(packet.data, [0xaa, 0xbb]);

    // The same bytes with the flag cleared differ only in the flag.
    let mut cleared = bytes.clone();
    cleared[0] &= !0x08;
    let plain = parse_space_packet(&cleared).unwrap();
    assert!(!plain.secondary_header);
    assert_eq!(plain.apid, packet.apid);
    assert_eq!(plain.data, packet.data);
}

#[test]
fn data_length_zero_means_one_data_byte_and_seven_total() {
    let bytes = hex(packet_vector("second").packet_hex);
    assert_eq!(&bytes[4..6], [0x00, 0x00], "vector has C = 0");
    assert_eq!(bytes.len(), 7);

    let packet = parse_space_packet(&bytes).unwrap();
    assert_eq!(packet.data, [0x7a]);

    let header = parse_space_packet_header(&bytes, MAX_PACKET_LEN).unwrap();
    assert_eq!(header.packet_len, 7);

    // A bare header can never be a complete packet.
    assert_eq!(
        parse_space_packet(&bytes[..6]),
        Err(CcsdsError::LengthMismatch {
            expected: 7,
            actual: 6
        })
    );
}

#[test]
fn packet_of_64_bytes_is_accepted() {
    let data: Vec<u8> = (0..58).collect();
    let bytes = spp(300, 9, &data);
    assert_eq!(bytes.len(), MAX_PACKET_LEN);

    let packet = parse_space_packet(&bytes).unwrap();
    assert_eq!(packet.apid, 300);
    assert_eq!(packet.data, data);
}

#[test]
fn packet_of_65_bytes_is_rejected_from_the_header_alone() {
    let too_long = CcsdsError::PacketTooLong {
        declared: 65,
        max: 64,
    };

    // Complete 65-byte packet.
    let bytes = spp(300, 9, &[0x55; 59]);
    assert_eq!(bytes.len(), 65);
    assert_eq!(parse_space_packet(&bytes), Err(too_long));

    // Only the header is present: the limit is still what gets reported,
    // so no buffer is ever sized from the declared length.
    assert_eq!(parse_space_packet(&bytes[..6]), Err(too_long));
    assert_eq!(parse_space_packet_header(&bytes[..6], 64), Err(too_long));

    // Largest length the field can express.
    assert_eq!(
        parse_space_packet(&hex("002ac001ffff")),
        Err(CcsdsError::PacketTooLong {
            declared: 65542,
            max: 64
        })
    );
}

#[test]
fn invalid_packet_vectors_return_their_error_category() {
    assert_eq!(
        parse_space_packet(&invalid_vector("spp_short_header")),
        Err(CcsdsError::TooShort { actual: 5 })
    );
    assert_eq!(
        parse_space_packet(&invalid_vector("spp_bad_version")),
        Err(CcsdsError::InvalidSppVersion { actual: 1 })
    );
    assert_eq!(
        parse_space_packet(&invalid_vector("spp_length_mismatch")),
        Err(CcsdsError::LengthMismatch {
            expected: 9,
            actual: 8
        })
    );
    assert_eq!(
        parse_space_packet(&invalid_vector("spp_trailing")),
        Err(CcsdsError::TrailingBytes {
            expected: 9,
            actual: 10
        })
    );
}

#[test]
fn telecommand_packet_type_is_rejected() {
    let mut bytes = hex(packet_vector("first").packet_hex);
    bytes[0] |= 0x10;
    assert_eq!(parse_space_packet(&bytes), Err(CcsdsError::InvalidSppType));
}

#[test]
fn every_nonzero_packet_version_is_rejected() {
    for version in 1..8u8 {
        let mut bytes = hex(packet_vector("first").packet_hex);
        bytes[0] |= version << 5;
        assert_eq!(
            parse_space_packet(&bytes),
            Err(CcsdsError::InvalidSppVersion { actual: version })
        );
    }
}

#[test]
fn header_fields_use_their_full_bit_width() {
    // APID 0x7FF, flags 01, sequence count 0x3FFF, C = 0.
    let packet = parse_space_packet(&hex("07ff7fff0000ee")).unwrap();
    assert_eq!(packet.apid, 0x07FF);
    assert!(!packet.secondary_header);
    assert_eq!(packet.sequence_flags, 1);
    assert_eq!(packet.sequence_count, 0x3FFF);
    assert_eq!(packet.data, [0xee]);
}

#[test]
fn every_truncated_prefix_of_every_packet_is_an_error_not_a_panic() {
    for vector in PACKETS {
        let bytes = hex(vector.packet_hex);
        for len in 0..bytes.len() {
            let expected = if len < 6 {
                CcsdsError::TooShort { actual: len }
            } else {
                CcsdsError::LengthMismatch {
                    expected: bytes.len(),
                    actual: len,
                }
            };
            assert_eq!(
                parse_space_packet(&bytes[..len]),
                Err(expected),
                "{} cut to {len} bytes",
                vector.name
            );
        }
    }
}
