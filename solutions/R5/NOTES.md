# Notatki projektowe

## 1. Dlaczego UHF, RS, AOS/M_PDU/SPP i konwersja APID to osobne moduły?

Każda z tych warstw odpowiada na inne pytanie i zmienia się z innego powodu:

- **UHF** (ramkowanie TYPE II, CRC-16) zależy od radia i modemu.
- **RS** to kodowanie kanałowe: naprawia błędy bitowe i nic nie wie o treści.
- **AOS/M_PDU/SPP** to transport: tnie i składa pakiety, pilnuje ciągłości ramek.
- **Konwersja APID** to znaczenie danych: które pole jest temperaturą i w jakich
  jednostkach. Zmienia się razem z ICD misji.

Rozdzielenie daje trzy konkretne korzyści. Każdą warstwę można testować osobno
na gotowych wektorach, bez radia i bez prawdziwego nagrania. Zmiana w jednej
(np. inne skrócenie kodu RS albo nowa mapa APID) nie rusza pozostałych. Błąd da
się przypisać do warstwy: zły CRC to problem kanału, luka w liczniku ramek to
problem transportu, zła wartość pola to problem mapy APID.

Ten crate obejmuje tylko transport. Dostaje bajty już po RS, a APID zwraca jako
nieprzezroczystą liczbę. W środku ma ten sam podział w mniejszej skali:
`aos.rs` nie wie nic o pakietach, `spp.rs` nie wie nic o ramkach, a tylko
`decoder.rs` łączy jedno z drugim.

## 2. Czym różnią się FHP=0, zwykły FHP, 2047 i 2046?

FHP mówi, gdzie w strefie zaczyna się pierwszy nowy pakiet. Bajty przed tym
miejscem należą do pakietu rozpoczętego wcześniej.

| FHP | Co jest w strefie | Gdy pakiet jest składany | Gdy żaden nie jest składany |
| --- | --- | --- | --- |
| `0` | nowy pakiet od pierwszego bajtu, bez kontynuacji | stary pakiet został urwany: `TruncatedPacket`, potem parsowanie od 0 | parsowanie od 0 |
| `1..=15` | `N` bajtów kontynuacji, potem nowy pakiet | prefiks musi dokładnie dokończyć stary pakiet; za krótki to `TruncatedPacket`, za długi to `LengthMismatch`; w obu przypadkach stary pakiet nie jest zwracany, a parsowanie rusza od `N` | `UnexpectedContinuation`, prefiks pominięty, parsowanie od `N` |
| `2047` | sama kontynuacja, żaden pakiet się nie zaczyna | strefa jest dopisywana; pakiet może się skończyć dokładnie na końcu strefy albo trwać dalej; gdyby skończył się wcześniej, to `LengthMismatch` | `UnexpectedContinuation`, strefa odrzucona |
| `2046` | wypełnienie (idle), nic nie należy do żadnego pakietu | stary pakiet został urwany: `TruncatedPacket` | nic |

FHP=0 jest w kodzie zwykłym przypadkiem `N` z pustym prefiksem, bez osobnej
gałęzi. Każda inna wartość (16..=2045 w tym profilu) to
`InvalidFirstHeaderPointer`.

Osobna trudność: stary pakiet mógł się urwać w środku własnego nagłówka, więc
jego długość nie jest jeszcze znana. Wtedy prefiks najpierw uzupełnia nagłówek
do 6 bajtów, nagłówek jest walidowany, i dopiero reszta prefiksu jest
porównywana z brakującą długością. Jeśli prefiks nie wystarcza nawet na
nagłówek, to jest to `TruncatedPacket`.

## 3. Dlaczego SPP używa `C = data_field_len - 1` i jak przetestowano granicę?

Standard wymaga, żeby pole danych pakietu miało co najmniej jeden bajt. Zapis
„długość minus jeden" sprawia, że niepoprawnej wartości zero nie da się
w ogóle zakodować, a 16-bitowe pole obejmuje pełny zakres 1..=65536 bajtów
zamiast marnować jedną wartość.

W kodzie przeliczenie jest w jednym miejscu (`parse_space_packet_header`):
`packet_len = 6 + C + 1`. Wszystko dalej używa już tylko `packet_len`, więc
pomyłka o jeden nie może pojawić się w dwóch miejscach niezależnie.

Testy granic:

- `C = 0`: wektor `second` ma 7 bajtów i jeden bajt danych; sam 6-bajtowy
  nagłówek z `C = 0` jest odrzucany jako niepełny pakiet.
- Górna granica: pakiet 64-bajtowy (`C = 57`) przechodzi, 65-bajtowy (`C = 58`)
  daje `PacketTooLong`. Błąd jest zwracany także wtedy, gdy na wejściu jest sam
  nagłówek, czyli limit jest sprawdzany przed jakimkolwiek buforowaniem danych.
- `C = 0xFFFF` daje `PacketTooLong { declared: 65542 }`, bez przepełnienia.
- W strumieniu: pakiet 64-bajtowy rozłożony na cztery ramki jest składany,
  a 65-bajtowy jest odrzucany przy pierwszej ramce i nic po nim nie zostaje
  w buforze.
- Każdy obcięty prefiks każdego wektora pakietu daje błąd, a nie panikę.

## 4. Jak wrócić do pracy po luce lub błędnym pakiecie bez nieograniczonego stanu i fałszywej resynchronizacji?

**Stan jest ograniczony z konstrukcji.** Dekoder trzyma najwyżej jedną
niepełną ramkę i jeden niepełny pakiet. Bufor pakietu rośnie dopiero po
walidacji nagłówka, a więc po sprawdzeniu długości względem limitu; przed
walidacją ma najwyżej 5 bajtów. Nigdzie nie ma alokacji o rozmiarze wziętym
z niesprawdzonego pola.

**Po błędzie stan jest porzucany, a nie naprawiany.** Luka w liczniku ramek,
błędny nagłówek M_PDU, za krótki lub za długi prefiks, ramka idle w środku
pakietu: w każdym z tych przypadków składany pakiet jest kasowany i zgłaszany
jest błąd. Dekoder nie próbuje doklejać danych, co do których nie ma pewności.

**Punktem ponownej synchronizacji jest wyłącznie FHP.** Po błędzie dekoder
czeka na następną ramkę z poprawnym nagłówkiem i zaczyna czytać pakiety tam,
gdzie wskazuje FHP. Nie przeszukuje danych w poszukiwaniu czegoś, co wygląda
jak nagłówek, bo sześć bajtów ładunku może przypadkiem wyglądać poprawnie. Gdy
pakiet w środku strefy jest błędny, reszta strefy jest odrzucana: jego pole
długości jest niewiarygodne, więc nie wiadomo, gdzie zaczyna się następny.
Sprawdza to test z „przynętą", w którym za błędnym nagłówkiem leżą bajty
wyglądające jak poprawny pakiet.

**Kolejność kroków jest stała**, co daje przewidywalne zdarzenia:

1. Błędny nagłówek AOS: błąd, ramka pominięta, stan bez zmian (ramka może
   należeć do innego satelity lub kanału, więc nic nie mówi o naszym).
2. Niezgodny licznik: `UnexpectedFrameCount`, składany pakiet skasowany.
3. Błędny nagłówek M_PDU: błąd, składany pakiet skasowany, historia licznika
   bez zmian.
4. Zapis licznika do historii. Późniejsze błędy pakietów jej nie cofają.
5. Przetwarzanie strefy.

Testy losowe (10 000 losowych bajtów oraz 20 strumieni po 500 ramek
z poprawnymi nagłówkami i złośliwą zawartością) sprawdzają po każdym `push`,
że w buforach jest najwyżej 24 + 64 bajty, i że wynik jest identyczny dla
każdego podziału wejścia.

## 5. Dlaczego luka AOS/SPP nie jest decyzją o uwierzytelnieniu ani ochroną przed powtórzeniem?

Licznik ramek i licznik sekwencji pakietów to zwykłe, jawne pola. Nie są
chronione żadnym kluczem: każdy, kto umie nadać ramkę, może wpisać dowolną
wartość, w tym dokładnie tę oczekiwaną. Poprawna ciągłość niczego więc nie
dowodzi o nadawcy.

W drugą stronę jest podobnie: luka najczęściej oznacza zanik sygnału, kolizję
albo restart nadajnika, a nie atak. Do tego licznik ma 24 bity i się zawija,
więc ta sama wartość wraca w normalnej pracy.

Dlatego `UnexpectedFrameCount` jest tu obserwacją transportową o jednym
skutku: nie wolno ufać częściowo złożonemu pakietowi. Ramka z luką i tak jest
przetwarzana, a duplikat i ramka wstecz idą tą samą ścieżką. Ochrona przed
powtórzeniem wymaga uwierzytelnionego licznika (np. MAC obejmującego licznik
i klucz) oraz osobnej decyzji „przyjąć czy odrzucić". To należy do warstwy
bezpieczeństwa i jest poza zakresem tego zadania.

## 6. Co trzeba zmienić dla prawdziwego profilu PW-Sat3, prawdziwego nagrania i wersjonowanego ICD `TcResult`/APID?

**Profil.**
- Prawdziwe SCID, VCID, długość ramki i limit pakietu trafiają do
  `CcsdsProfile`; kod dekodera tego nie wymaga. Profil powinien dostać numer
  wersji i być ładowany z konfiguracji, a nie z `Default`.
- Jeśli misja używa kilku kanałów wirtualnych, potrzebny jest jeden dekoder na
  VCID i rozdzielacz ramek przed nimi. Dziś obcy VCID jest błędem.
- Pola AOS pominięte w tym zadaniu: strefa wstawek (insert zone), OCF, FECF,
  kontrola błędów nagłówka, flaga powtórki i cykl licznika w bajcie
  sygnalizacji. Dziś każdy niezerowy bajt sygnalizacji jest odrzucany.
- Wypełnienie strefy: prawdziwe łącze zwykle dopełnia strefę pakietami idle
  (APID `0x7FF`). Ten profil zakłada brak wypełnienia, więc dekoder zwróciłby
  je jako zwykłe pakiety. Trzeba dodać ich odfiltrowanie.
- Typ pakietu: tu przyjmowana jest tylko telemetria.

**Prawdziwe nagranie.**
- Przed tym modułem muszą stanąć synchronizacja ramek (znacznik ASM),
  derandomizacja i dekoder RS ze skróceniem właściwym dla misji. Ramki,
  których RS nie naprawił, powinny być zgłaszane jako utracone, a nie
  przekazywane dalej.
- Testy na nagraniu z rzeczywistego łącza lub stanowiska naziemnego: luki
  wielu ramek, początek odbioru w środku pakietu, restart nadajnika.
- Przydadzą się liczniki (pakiety, luki, błędne ramki) i znaczniki czasu
  odbioru dodawane poza dekoderem.

**ICD `TcResult` i APID.**
- Osobny moduł nad tym dekoderem: mapa APID → typ wiadomości, wersjonowana
  razem z ICD, z jawnym zachowaniem dla nieznanego APID i nieznanej wersji.
- Interpretacja nagłówka wtórnego (np. czasu), gdy flaga jest ustawiona. Dziś
  jego bajty zostają w surowym polu danych.
- Składanie na poziomie pakietów według flag sekwencji i kontrola licznika
  sekwencji osobno dla każdego APID. Dziś oba pola są tylko zwracane.
- Semantyka `TcResult`, autoryzacja poleceń i ochrona przed powtórzeniem
  należą do warstwy wyżej i wymagają uwierzytelnienia, którego ten moduł nie
  ma i mieć nie powinien.
