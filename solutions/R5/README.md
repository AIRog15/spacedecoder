# r5-ccsds

Dekoder łącza w dół CCSDS: ramka AOS → M_PDU → Space Packet. Biblioteka w Rust,
bez zewnętrznych zależności, bez `unsafe`, z ograniczonym zużyciem pamięci.

Wejściem są bajty już po dekodowaniu kanałowym (po Reed–Solomonie). Biblioteka
nie zajmuje się radiem, kodowaniem kanałowym, AX.25 ani znaczeniem danych
w pakietach. APID jest odczytywany i zwracany, ale nie jest interpretowany.

## Profil

Domyślny profil (`CcsdsProfile::default()`) to syntetyczny profil z zadania.
Nie jest to profil produkcyjny PW-Sat3.

| Parametr | Wartość |
| --- | --- |
| Nagłówek główny AOS | 6 bajtów |
| Nagłówek M_PDU | 2 bajty |
| Strefa pakietów M_PDU | 16 bajtów |
| Cała ramka AOS | 24 bajty |
| Spacecraft ID | `0x35` |
| Virtual Channel ID | `0x02` |
| Bajt sygnalizacji AOS | `0x00` |
| Największy Space Packet (z nagłówkiem) | 64 bajty |

Identyfikatory, długość strefy i limit pakietu pochodzą z `CcsdsProfile`.
Długość ramki i zakres poprawnych wartości FHP są z nich wyliczane, więc inny
profil nie wymaga zmian w kodzie dekodera.

## Interfejs

```rust
pub const MAX_PACKET_LEN: usize = 64;

pub struct CcsdsProfile { spacecraft_id, virtual_channel_id, packet_zone_len, max_packet_len }
pub struct AosPrimaryHeader { version, spacecraft_id, virtual_channel_id, frame_count, signaling }
pub struct AosFrame { spacecraft_id, virtual_channel_id, frame_count, first_header_pointer, packet_zone }
pub struct SpacePacketHeader { apid, secondary_header, sequence_flags, sequence_count, packet_len }
pub struct SpacePacket { apid, secondary_header, sequence_flags, sequence_count, data }

pub enum CcsdsEvent { Packet(SpacePacket), Error(CcsdsError) }

// Parsowanie jednorazowe
pub fn parse_aos_frame(data: &[u8], profile: &CcsdsProfile) -> Result<AosFrame, CcsdsError>;
pub fn parse_aos_primary_header(data: &[u8], profile: &CcsdsProfile) -> Result<AosPrimaryHeader, CcsdsError>;
pub fn parse_mpdu_header(data: &[u8], profile: &CcsdsProfile) -> Result<u16, CcsdsError>;
pub fn parse_space_packet(data: &[u8]) -> Result<SpacePacket, CcsdsError>;
pub fn parse_space_packet_header(data: &[u8], max_packet_len: usize) -> Result<SpacePacketHeader, CcsdsError>;

// Dekoder strumieniowy
impl DownlinkDecoder {
    pub fn new(profile: CcsdsProfile) -> Self;
    pub fn push(&mut self, data: &[u8]) -> Vec<CcsdsEvent>;
    pub fn finish(&mut self) -> Vec<CcsdsEvent>;
    pub fn reset(&mut self);
    pub fn profile(&self) -> &CcsdsProfile;
    pub fn last_frame_count(&self) -> Option<u32>;
    pub fn buffered_len(&self) -> usize;
}
```

`last_frame_count` i `buffered_len` są dodatkiem do wymaganego interfejsu.
Pozwalają z zewnątrz sprawdzić historię licznika ramek i zajętość buforów.

### Błędy

Wszystkie błędy to warianty `CcsdsError`. Żadna funkcja publiczna nie panikuje.

| Wariant | Kiedy |
| --- | --- |
| `InvalidFrameLength` | ramka podana do `parse_aos_frame` nie ma dokładnie długości z profilu |
| `InvalidAosVersion` | wersja ramki inna niż `01` |
| `UnexpectedSpacecraft` | SCID inny niż w profilu |
| `UnexpectedVirtualChannel` | VCID inny niż w profilu |
| `UnsupportedSignaling` | bajt sygnalizacji różny od `0x00` |
| `ReservedSpareNotZero` | niezerowe bity zarezerwowane w nagłówku M_PDU |
| `InvalidFirstHeaderPointer` | FHP poza strefą i różny od 2046 oraz 2047 |
| `TooShort` | mniej niż 6 bajtów nagłówka pakietu |
| `InvalidSppVersion` | wersja pakietu inna niż `000` |
| `InvalidSppType` | typ pakietu inny niż telemetria |
| `PacketTooLong` | zadeklarowana długość pakietu ponad limit |
| `LengthMismatch` | bajtów jest mniej lub więcej, niż wymaga długość pakietu |
| `TrailingBytes` | w parsowaniu jednorazowym: bajty za końcem pakietu |
| `UnexpectedContinuation` | ramka niesie kontynuację, a żaden pakiet nie jest składany |
| `UnexpectedFrameCount` | licznik ramek inny niż poprzedni + 1 (mod 2^24) |
| `TruncatedPacket` | składany pakiet został przerwany przez nowy pakiet lub ramkę idle |
| `TruncatedAtEof` | strumień skończył się w środku ramki lub pakietu |

## Przykłady

Parsowanie jednego pakietu:

```rust
use r5_ccsds::parse_space_packet;

let packet = parse_space_packet(&[0x00, 0x2a, 0xc0, 0x01, 0x00, 0x02, b'a', b'b', b'c'])?;
assert_eq!(packet.apid, 42);
assert_eq!(packet.sequence_count, 1);
assert_eq!(packet.data, b"abc");
```

Dekodowanie strumienia podawanego w dowolnych kawałkach:

```rust
use r5_ccsds::{CcsdsEvent, CcsdsProfile, DownlinkDecoder};

let mut decoder = DownlinkDecoder::new(CcsdsProfile::default());
for chunk in incoming_chunks {
    for event in decoder.push(chunk) {
        match event {
            CcsdsEvent::Packet(packet) => handle(packet),
            CcsdsEvent::Error(error) => log(error),
        }
    }
}
for event in decoder.finish() {
    // Najwyżej jeden TruncatedAtEof.
}
```

Wynik dla danego strumienia nie zależy od tego, jak został podzielony na
wywołania `push`. Błąd jest zdarzeniem w strumieniu: dekoder po nim działa
dalej.

## Układ katalogów

```text
src/
  lib.rs       eksporty i przykład w dokumentacji
  error.rs     CcsdsError
  profile.rs   CcsdsProfile, MAX_PACKET_LEN
  aos.rs       nagłówek AOS, nagłówek M_PDU, parse_aos_frame
  spp.rs       nagłówek i parsowanie Space Packet
  decoder.rs   DownlinkDecoder
tests/
  common/      wektory przepisane z fixtures/r5_vectors.json i funkcje pomocnicze
  spp.rs       parsowanie pakietów
  aos.rs       parsowanie ramek i nagłówka M_PDU
  streaming.rs składanie pakietów, podział wejścia, finish, reset
  recovery.rs  kolejność błędów i powrót do pracy po błędzie
  robustness.rs losowe i obcięte wejścia, limity pamięci
fixtures/
  r5_vectors.json  zamrożone wektory z zadania (testy ich nie czytają)
```

## Weryfikacja

Wymagany jest Rust 1.100.0.

```text
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Testy nie potrzebują sieci, sprzętu ani plików spoza projektu. Wektory z JSON-a
są wpisane w `tests/common/mod.rs` jako stałe.
