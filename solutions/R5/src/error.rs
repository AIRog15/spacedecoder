use std::fmt;

/// Every way a frame, an M_PDU header, a Space Packet or a stream can be
/// rejected. Errors are values: the streaming decoder reports them as events
/// and keeps running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcsdsError {
    /// A one-shot AOS frame is not exactly one configured frame long.
    InvalidFrameLength { expected: usize, actual: usize },
    /// Transfer Frame Version Number is not the AOS value `01`.
    InvalidAosVersion { actual: u8 },
    /// Spacecraft Identifier differs from the profile.
    UnexpectedSpacecraft { expected: u8, actual: u8 },
    /// Virtual Channel Identifier differs from the profile.
    UnexpectedVirtualChannel { expected: u8, actual: u8 },
    /// Signaling Field is not `0x00`.
    UnsupportedSignaling { actual: u8 },
    /// The five reserved spare bits of the M_PDU header are not zero.
    ReservedSpareNotZero { actual: u8 },
    /// First Header Pointer is neither inside the packet zone nor a special
    /// value.
    InvalidFirstHeaderPointer { actual: u16 },
    /// Fewer bytes than a Space Packet primary header.
    TooShort { actual: usize },
    /// Packet Version Number is not `000`.
    InvalidSppVersion { actual: u8 },
    /// Packet Type is not telemetry (`0`).
    InvalidSppType,
    /// Declared complete packet length exceeds the configured maximum.
    PacketTooLong { declared: usize, max: usize },
    /// Fewer or more bytes than the packet length requires. In one-shot
    /// parsing `expected` is the declared packet length and `actual` the
    /// input length; in reassembly `expected` is the number of bytes the
    /// partial packet still needed and `actual` the continuation bytes the
    /// frame carried for it.
    LengthMismatch { expected: usize, actual: usize },
    /// One-shot input continues past the end of the declared packet.
    TrailingBytes { expected: usize, actual: usize },
    /// A frame carries continuation data but no packet is being reassembled.
    UnexpectedContinuation,
    /// Virtual Channel Frame Count is not the previous valid count plus one.
    UnexpectedFrameCount { expected: u32, actual: u32 },
    /// A partial packet was cut off by a frame that starts a new packet too
    /// early or carries idle data only.
    TruncatedPacket,
    /// The stream ended inside a frame or inside a packet.
    TruncatedAtEof,
}

impl fmt::Display for CcsdsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidFrameLength { expected, actual } => {
                write!(f, "AOS frame must be {expected} bytes, got {actual}")
            }
            Self::InvalidAosVersion { actual } => {
                write!(f, "unsupported AOS transfer frame version {actual:#04b}")
            }
            Self::UnexpectedSpacecraft { expected, actual } => {
                write!(
                    f,
                    "spacecraft id {actual:#04x} does not match profile {expected:#04x}"
                )
            }
            Self::UnexpectedVirtualChannel { expected, actual } => {
                write!(
                    f,
                    "virtual channel id {actual:#04x} does not match profile {expected:#04x}"
                )
            }
            Self::UnsupportedSignaling { actual } => {
                write!(f, "unsupported AOS signaling field {actual:#04x}")
            }
            Self::ReservedSpareNotZero { actual } => {
                write!(f, "M_PDU reserved spare bits are {actual:#07b}, not zero")
            }
            Self::InvalidFirstHeaderPointer { actual } => {
                write!(
                    f,
                    "first header pointer {actual} is outside the packet zone"
                )
            }
            Self::TooShort { actual } => {
                write!(f, "space packet header needs 6 bytes, got {actual}")
            }
            Self::InvalidSppVersion { actual } => {
                write!(f, "unsupported space packet version {actual}")
            }
            Self::InvalidSppType => write!(f, "space packet type is not telemetry"),
            Self::PacketTooLong { declared, max } => {
                write!(
                    f,
                    "space packet declares {declared} bytes, maximum is {max}"
                )
            }
            Self::LengthMismatch { expected, actual } => {
                write!(
                    f,
                    "length mismatch: expected {expected} bytes, got {actual}"
                )
            }
            Self::TrailingBytes { expected, actual } => {
                write!(f, "space packet is {expected} bytes but input has {actual}")
            }
            Self::UnexpectedContinuation => {
                write!(f, "continuation data without a packet in progress")
            }
            Self::UnexpectedFrameCount { expected, actual } => {
                write!(f, "expected frame count {expected}, got {actual}")
            }
            Self::TruncatedPacket => write!(f, "partial space packet was never completed"),
            Self::TruncatedAtEof => write!(f, "stream ended inside a frame or packet"),
        }
    }
}

impl std::error::Error for CcsdsError {}
