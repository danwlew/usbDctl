# deepctl

[English](README.md) | **Polski**

Alternatywne oprogramowanie do ekranu obudowy **DeepCool CH270 DIGITAL** (USB `3633:0016`) na Windows.
Obsługuje też **CH170 DIGITAL** i **CH690 DIGITAL**, bo mają ten sam protokół.
Program jest napisany w Rust i składa się z kilku samodzielnych plików `.exe`, które działają bez .NET i bez dodatkowych bibliotek.

> **Sam ekran nie wymaga sterownika.** To standardowe urządzenie USB HID, więc Windows obsługuje je wbudowanym
> sterownikiem od razu po podłączeniu kabla. Oprogramowanie DeepCool nie jest potrzebne (zamknij je, patrz [Rozwiązywanie problemów](#rozwiązywanie-problemów)).

> **Potrzebny jest sterownik czujników.** Windows udostępnia temperaturę i moc CPU oraz obroty wentylatorów
> tylko przez sterownik. Są dwie drogi (patrz [Czujniki](#czujniki)):
> - **LibreHardwareMonitor (LHM)**, zalecany, daje wszystkie odczyty. Rozpakuj go do folderu programu,
>   a aplikacja sama go ustawi i będzie uruchamiać w tle.
> - **Tryb zapasowy**: sam sterownik [PawnIO](https://pawnio.eu/) daje temperaturę i moc CPU, ale bez wentylatorów.

Projekt nie jest powiązany z firmą DeepCool. „DeepCool” to znak towarowy jego właściciela.

## Spis treści

- [Możliwości](#możliwości)
- [Instalacja](#instalacja)
- [Pierwsze uruchomienie](#pierwsze-uruchomienie)
- [Aplikacja](#aplikacja-deepctl-appexe)
- [Czujniki](#czujniki)
- [Konfiguracja](#konfiguracja)
- [Wiersz poleceń](#wiersz-poleceń)
- [Pliki programu](#pliki-programu)
- [Rozwiązywanie problemów](#rozwiązywanie-problemów)
- [Jak to działa](#jak-to-działa)
- [Budowanie](#budowanie)
- [Ograniczenia](#ograniczenia)
- [Licencja](#licencja)

## Możliwości

- **Własna rotacja trybów**: dowolna kolejność trybów (CPU, CPU z wentylatorem, GPU, test) i osobny czas dla każdego kroku.
- **Kroki zależne od obciążenia**: krok może się pokazywać tylko wtedy, gdy użycie CPU lub GPU przekracza próg.
  Na przykład GPU pojawia się tylko w grze, a gdy obciążenie spada, ekran od razu wraca do CPU.
- **Graficzny konfigurator** z podglądem cyklu na osi czasu, opartym na bieżących odczytach albo na symulacji obciążenia.
- **Zasobnik systemowy**: okno chowa się do zasobnika, a w zasobniku mogą być dodatkowe ikony z temperaturą CPU i GPU w °C, każda w wybranym kolorze.
- **Autostart z Windows**, bez uprawnień administratora.
- **Wybór konkretnego czujnika obrotów**: pompy, wentylatora z płyty głównej albo wentylatora karty graficznej.
- **LibreHardwareMonitor konfigurowany sam**: wystarczy wrzucić LHM do folderu programu.
- **Tryb zapasowy bez LHM**: temperatura i moc CPU przez sterownik PawnIO.
- **Przeładowanie na żywo**: zapis ustawień działa od razu, bez restartu.
- **Odporność**: po odłączeniu USB albo uśpieniu komputera program sam łączy się ponownie.
- **Język polski i angielski**, przełączany w locie.
- **Instalator z trybem portable**, bez uprawnień administratora.

## Instalacja

Pobierz z [Releases](https://github.com/danwlew/deepctl/releases) jeden z plików:

- **`deepctl-setup-<wersja>.exe`**: instalator z dwoma trybami do wyboru w oknie:
  - **Instalacja**: pliki trafiają domyślnie do `%LOCALAPPDATA%\Programs\deepctl`. Instalator dodaje skrót
    w Menu Start i wpis w *Ustawienia → Aplikacje → Zainstalowane aplikacje*, skąd można program odinstalować.
    Opcjonalnie dodaje też skrót na pulpicie i autostart. Ponowne uruchomienie instalatora aktualizuje program, a ustawienia zostają.
  - **Portable**: zapisuje same pliki w wybranym folderze, np. na pendrive. Nie tworzy skrótów ani wpisów w systemie,
    więc żeby usunąć program, wystarczy skasować folder.
- **`deepctl-<wersja>-portable.zip`**: te same pliki do rozpakowania ręcznie.

Instalator nie wymaga uprawnień administratora. Pliki nie są podpisane cyfrowo, więc przy pierwszym uruchomieniu
SmartScreen może pokazać „System Windows ochronił ten komputer”. Wtedy wybierz *Więcej informacji → Uruchom mimo to*.

**Odinstalowanie** (z „Zainstalowanych aplikacji” albo `uninstall.exe` w folderze programu) zamyka działający program
i usuwa jego pliki, skróty, autostart, wpis w systemie oraz zadania w tle (LHM i odczyt CPU).
Ustawienia (`config.toml`, `gui.toml`) zostają, chyba że zaznaczysz ich usunięcie. Pliki LibreHardwareMonitor też zostają.

**Aktualizacja z 0.5 (nazwa „deepcool-ctl”)**: instalator 0.6 wykryje starą wersję i poprosi o jej odinstalowanie.
Przycisk w oknie uruchamia stary deinstalator. Ustawienia możesz potem przenieść, kopiując `config.toml` i `gui.toml`.

### Instalacja bez okna (skrypty)

```powershell
.\deepctl-setup-0.6.0.exe --silent --dir C:\Tools\deepctl --desktop --autostart --launch
```

| przełącznik | znaczenie |
|---|---|
| `--silent` | bez okna; kod wyjścia 0 = sukces, 1 = błąd |
| `--dir <folder>` | folder docelowy (domyślnie `%LOCALAPPDATA%\Programs\deepctl`) |
| `--portable` | tylko pliki, bez skrótów i wpisów w systemie |
| `--desktop` | skrót na pulpicie |
| `--autostart` | uruchamianie z Windows (schowany w zasobniku) |
| `--launch` | uruchom po instalacji |
| `--uninstall` | odinstalowanie (z `--silent` bez okna) |
| `--remove-settings` | przy odinstalowaniu usuń też `config.toml` i `gui.toml` |

## Pierwsze uruchomienie

1. **Zamknij DeepCool Setup / DeepCool DIGITAL.** Dwa programy wysyłające dane na ten sam ekran będą się nadpisywać.
2. Uruchom **deepctl** z Menu Start albo `deepctl-app.exe`.
3. Wskaźnik w prawym górnym rogu okna powinien zrobić się zielony („Ekran połączony”). Jeśli jest pomarańczowy, zajrzyj do [Rozwiązywania problemów](#rozwiązywanie-problemów).
4. Zapewnij odczyty czujników, czyli LHM albo PawnIO. Pasek na górze okna podpowiada, czego brakuje, i ma przyciski do pobrania.
5. Ustaw rotację i kliknij **Zapisz**.

## Aplikacja (`deepctl-app.exe`)

- **Rotacja**: lista kroków. Każdy krok ma:
  - **Co pokazać**: CPU (temperatura, moc, użycie, zegar), CPU z wentylatorem (temperatura, moc, użycie, obroty), GPU (temperatura, moc, użycie, zegar) albo test segmentów;
  - **Jak długo**: czas w sekundach;
  - **Kiedy**: zawsze albo „tylko gdy użycie CPU/GPU ≥ X %”. Taki krok jest pomijany, gdy obciążenie jest za małe, i przerywany, gdy spadnie w trakcie.

  Kroki można przesuwać, dodawać i usuwać. **Zapisz** stosuje zmiany od razu, a **Cofnij zmiany** i **Domyślne** przywracają poprzednie ustawienia.
- **Podgląd cyklu**: kolorowa oś czasu pokazuje, co i kiedy będzie na ekranie. Opiera się na bieżących odczytach
  albo na suwakach symulacji obciążenia CPU i GPU. Po najechaniu na fragment osi widać jego szczegóły.
- **Bieżące odczyty**: wartości wysyłane na ekran i ich źródło.
- **Stan ekranu** w prawym górnym rogu:
  - zielony: połączony;
  - pomarańczowy: czekam na ekran;
  - czerwony: sterowanie zatrzymane, z przyciskiem „Uruchom ponownie”.
- **Zasobnik**: zamknięcie albo minimalizacja chowa okno, a sterowanie działa dalej. Kliknięcie ikony albo „Pokaż okno” przywraca okno.
  „Zakończ” w menu ikony wyłącza aplikację. Ponowne uruchomienie exe pokazuje już działające okno, zamiast startować drugą kopię.
- **Temperatury w zasobniku**: dwie osobne ikony z temperaturą CPU i GPU w °C, każda w wybranym kolorze.
  Każdą można wyłączyć. Windows chowa nowe ikony pod strzałką ^ na pasku zadań, więc przeciągnij je na pasek,
  by były zawsze widoczne. Bez odczytu ikona pokazuje „--”.
- **Autostart**: pole „Uruchamiaj z Windows” dodaje wpis w `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
  (tylko dla bieżącego użytkownika). Aplikacja startuje wtedy schowana w zasobniku (`--tray`).
  Po przeniesieniu exe w inne miejsce zaznacz pole ponownie.
- **Ustawienia ogólne**: odświeżanie ekranu, jednostka temperatury, źródło odczytów, adres LHM, wybór karty graficznej,
  wybór wentylatora oraz stan i wyłączanie zadań w tle (LHM, odczyt CPU przez PawnIO).
- **Wentylator**: lista wszystkich czujników obrotów z LHM (płyta, pompa, karta graficzna) z bieżącymi obrotami.
  Wybrany czujnik trafia do trybu „CPU z wentylatorem”. „Automatycznie” bierze pierwszy wentylator z pasującą nazwą.
- **Język**: polski lub angielski. Przełączenie zmienia od razu okno, menu ikony i komunikaty.

## Czujniki

| źródło | co daje |
|---|---|
| **LibreHardwareMonitor** (zalecane) | wszystko: temperatura, moc, użycie i zegar CPU, wentylatory, dane GPU (NVIDIA, AMD, Intel) |
| **tryb zapasowy z PawnIO** | temperatura i moc CPU (Intel, AMD Ryzen) przez sterownik PawnIO; użycie i zegar CPU z Windows; GPU NVIDIA przez `nvidia-smi`. **Bez obrotów wentylatorów** |
| tryb zapasowy bez PawnIO | tylko użycie i zegar CPU oraz GPU NVIDIA |

W trybie *automatycznie* (domyślnym) aplikacja używa LHM, gdy działa, a gdy nie działa, przechodzi na tryb zapasowy.
Po awarii LHM próbuje go ponownie co 30 s.

### LibreHardwareMonitor

Pobierz `LibreHardwareMonitor.zip` ze [strony wydań](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/latest)
i rozpakuj go do folderu programu, bezpośrednio albo w podfolderze, np. `deepctl\LibreHardwareMonitor\`.
Przy następnym otwarciu okna aplikacja:

1. ustawi LHM w pliku `LibreHardwareMonitor.config`:
   - serwer WWW tylko na tym komputerze (`127.0.0.1`, port z `lhm_url`), bez hasła;
   - start schowany w zasobniku, a zamknięcie chowa go do zasobnika;
   - pozostałe ustawienia LHM zostają bez zmian;
2. raz zapyta o zgodę administratora (UAC) i utworzy zadanie *„deepctl LibreHardwareMonitor”* w Harmonogramie zadań,
   które uruchamia LHM z uprawnieniami przy logowaniu;
3. od razu uruchomi LHM. Później uruchamia go już bez pytania, gdy nie działa.

Przy pierwszym starcie nowy LHM może zapytać o instalację sterownika **PawnIO**. Zgódź się, bo bez niego nie ma odczytów CPU.
Jeśli odmówisz zgody administratora, aplikacja przestanie pytać sama, a w oknie zostanie przycisk „Ustaw i uruchom LHM”.
„Wyłącz LHM w tle” w *Ustawieniach ogólnych* usuwa zadanie.

Możesz też uruchamiać LHM samodzielnie: jako administrator, z włączonym *Options → Remote Web Server → Run* (port 8085).
Wtedy aplikacja go nie rusza.

### Tryb zapasowy z PawnIO (bez LHM)

1. Zainstaluj sterownik [PawnIO](https://pawnio.eu/). Jeśli kiedyś uruchamiałeś nowy LHM, sterownik może już być zainstalowany.
2. Przy otwartym oknie aplikacja wykryje PawnIO, raz zapyta o zgodę administratora i utworzy zadanie
   *„deepctl czujniki CPU”*. To zadanie uruchamia przy logowaniu `deepctl-sensors.exe` z uprawnieniami.
   Jeśli w folderze jest LHM, aplikacja konfiguruje LHM, a tryb zapasowy włączysz przyciskiem „Włącz odczyt CPU”.
3. Pomocnik czyta temperaturę pakietu i moc CPU i podaje je aplikacji tylko na tym komputerze (`127.0.0.1:8086`).
   Źródło odczytów w oknie zmieni się na „sysinfo + nvidia-smi + PawnIO”.

Obsługiwane procesory:

- **Intel**: temperatura pakietu (TjMax minus odczyt czujnika) i moc pakietu (liczniki energii RAPL);
- **AMD Ryzen 1000–9000** (rodziny 17h–1Ah): temperatura Tctl i moc pakietu (liczniki energii RAPL).
  Na części starszych modeli (np. Ryzen 7 2700X) Tctl jest celowo zawyżony o 10–20 °C.

„Wyłącz odczyt CPU w tle” w *Ustawieniach ogólnych* usuwa zadanie.

## Konfiguracja

### `config.toml`: ustawienia ekranu

Plik leży obok exe. Brakujący plik program tworzy z wartościami domyślnymi.
Zmiany zapisane ręcznie działają od razu, bo program sam przeładowuje plik.

| opcja | domyślnie | znaczenie |
|---|---|---|
| `interval_ms` | `1000` | co ile odświeżać ekran, 200–10000 ms |
| `fahrenheit` | `false` | temperatury w °F zamiast °C |
| `source` | `"auto"` | źródło odczytów: `auto`, `lhm` (tylko LHM) albo `fallback` (tylko zapasowe) |
| `lhm_url` | `"http://127.0.0.1:8085/data.json"` | adres serwera WWW LHM |
| `gpu_match` | `""` | fragment nazwy karty graficznej, gdy jest kilka; puste = karta dedykowana przed zintegrowaną |
| `cpu_fan_match` | `"cpu"` | fragment nazwy wentylatora, gdy nie wybrano konkretnego czujnika |
| `cpu_fan_sensor` | `""` | identyfikator konkretnego czujnika obrotów z LHM (lista: `deepctl.exe sensors`); puste = według `cpu_fan_match` |
| `[[rotation]]` | CPU 10 s, GPU 10 s gdy ≥ 20 % | kroki rotacji, po kolei |

Każdy krok `[[rotation]]` ma:

| pole | znaczenie |
|---|---|
| `mode` | `cpu`, `cpu_fan`, `gpu` albo `test` |
| `seconds` | jak długo pokazywać krok (domyślnie 10) |
| `min_usage` | opcjonalnie: pokazuj krok tylko, gdy użycie CPU (dla `gpu`: GPU) ≥ próg w % |

Przykład:

```toml
interval_ms = 1000
source = "auto"

[[rotation]]
mode = "cpu"
seconds = 15

[[rotation]]
mode = "gpu"
seconds = 8
min_usage = 20    # GPU tylko pod obciążeniem (gra, render)

[[rotation]]
mode = "cpu_fan"
seconds = 5
```

### `gui.toml`: ustawienia aplikacji

Zapisywany przez aplikację od razu po zmianie.

| opcja | domyślnie | znaczenie |
|---|---|---|
| `language` | `"pl"` | `pl` albo `en` |
| `close_to_tray` | `true` | zamknięcie i minimalizacja chowają okno do zasobnika |
| `tray_cpu` / `tray_gpu` | `show = true`, kolor | ikona z temperaturą w zasobniku: `show` oraz `color = [r, g, b]` |
| `lhm_auto` | `true` | sama konfiguruje LHM albo tryb zapasowy; wyłącza się, gdy odmówisz zgody UAC |

## Wiersz poleceń

`deepctl.exe` to wersja konsolowa do diagnostyki i do pracy bez okna.

| polecenie | działanie |
|---|---|
| `deepctl.exe list` | szuka ekranów DeepCool (VID `3633`) |
| `deepctl.exe sensors` | pokazuje bieżące odczyty i ich źródło; z LHM wypisuje też wszystkie wentylatory z identyfikatorami do `cpu_fan_sensor` |
| `deepctl.exe show <tryb> -s <sekundy>` | pokazuje jeden tryb (`cpu`, `cpu_fan`, `gpu`, `test`) przez podany czas |
| `deepctl.exe run` | pętla sterowania z rotacją, jak w aplikacji |
| `deepctl.exe run --dry-run` | wypisuje pakiety zamiast wysyłać je na ekran |
| `-c <plik.toml>` | inny plik ustawień (przełącznik globalny) |

`deepctl-app.exe [--tray] [ścieżka\config.toml]`: `--tray` uruchamia aplikację schowaną w zasobniku. Tak uruchamia ją autostart.

`deepctl-bg.exe` to sama pętla sterowania, bez okna i bez ikony. Autostart przez Harmonogram zadań:

```powershell
schtasks /Create /TN deepctl /SC ONLOGON /RL LIMITED /TR "C:\Tools\deepctl\deepctl-bg.exe" /F
```

Zatrzymanie: `taskkill /IM deepctl-bg.exe`.

Naraz może sterować ekranem tylko jedna kopia: aplikacja, `deepctl-bg.exe` albo `deepctl.exe run`. Kolejna zgłosi, że ekran jest zajęty.

## Pliki programu

| plik | do czego |
|---|---|
| `deepctl-app.exe` | **główna aplikacja**: steruje ekranem i ma okno ustawień, zasobnik i autostart |
| `deepctl.exe` | wersja konsolowa: polecenia, podgląd, diagnostyka |
| `deepctl-bg.exe` | sama pętla sterowania bez okna |
| `deepctl-sensors.exe` | pomocnik trybu zapasowego: temperatura i moc CPU przez PawnIO, uruchamiany z uprawnieniami przez zadanie |
| `uninstall.exe` | deinstalator (tylko przy instalacji, nie w wersji portable) |
| `config.toml` | ustawienia ekranu i rotacji |
| `gui.toml` | ustawienia aplikacji |
| `deepctl.log`, `deepctl-sensors.log` | dzienniki; plik większy niż 1 MB zaczyna się od nowa |
| `deepctl.lock` | blokada „jedna kopia naraz” |

Zadania w Harmonogramie zadań, tworzone tylko za zgodą UAC:

- *deepctl LibreHardwareMonitor*;
- *deepctl czujniki CPU*.

## Rozwiązywanie problemów

| objaw | co zrobić |
|---|---|
| „Czekam na ekran” / „nie znaleziono ekranu DeepCool” | sprawdź, czy kabel USB obudowy jest podłączony do złącza USB 2.0 na płycie głównej; `deepctl.exe list` powinien pokazać ekran |
| „nie można otworzyć ekranu” | ekran zajmuje inny program, zwykle DeepCool Setup / DeepCool DIGITAL. Zamknij go, także w zasobniku |
| na ekranie brak temperatury i mocy CPU | brak sterownika czujników; zobacz [Czujniki](#czujniki) i pasek na górze okna |
| brak obrotów wentylatora | obroty daje tylko LHM; wybierz właściwy czujnik w *Ustawieniach ogólnych → Wentylator* |
| LHM działa, ale aplikacja go nie widzi | w LHM włącz *Options → Remote Web Server → Run* i sprawdź port w `lhm_url`; LHM musi działać jako administrator |
| nie ma ikon temperatur w zasobniku | Windows chowa nowe ikony pod strzałką ^; przeciągnij je na pasek zadań |
| SmartScreen blokuje uruchomienie | *Więcej informacji → Uruchom mimo to* (pliki nie są podpisane) |
| dziwna temperatura AMD w trybie zapasowym | to Tctl; na części starszych Ryzenów jest zawyżony o 10–20 °C. Szczegóły w `deepctl-sensors.log` |

## Jak to działa

- **Ekran** to urządzenie USB HID (VID `0x3633`, PID `0x0016` dla CH270, `0x0013` dla CH170, `0x001B` dla CH690).
  Program wysyła mu co `interval_ms` 64-bajtowy pakiet z trybem i wartościami: temperatura (`f32`), moc, użycie, zegar i obroty.
  Pakiet kończy się sumą kontrolną.
  Windows obsługuje ekran wbudowanym sterownikiem klasy HID (`hidusb.sys`), więc do zapisu na ekran nie trzeba
  dodatkowego sterownika ani uprawnień administratora; aplikacja rozmawia z nim przez `hidapi`.
- **Rotacja** wybiera krok według czasu i obciążenia. Krok z warunkiem jest pomijany albo przerywany, gdy obciążenie spada.
- **Odczyty** pochodzą z serwera WWW LibreHardwareMonitor (`data.json`) albo z trybu zapasowego.
  W trybie zapasowym użycie i zegar CPU dają Windows i `sysinfo`, dane GPU NVIDIA daje `nvidia-smi`,
  a temperaturę i moc CPU daje pomocnik `deepctl-sensors.exe`. Pomocnik korzysta z dwóch oficjalnych, podpisanych modułów PawnIO:
  - `IntelMSR`: rejestry MSR `0x1B1`, `0x1A2`, `0x606` i `0x611`;
  - `AMDFamily17`: rejestr SMN `0x59800` oraz MSR `0xC0010299` i `0xC001029B`.
- **Uprawnienia**: aplikacja działa bez uprawnień administratora. Uprawnień wymagają tylko LHM i pomocnik PawnIO,
  dlatego uruchamiają je zadania Harmonogramu, utworzone raz za zgodą UAC.
  Oba podają dane wyłącznie na `127.0.0.1`.

## Budowanie

Wymaga Rust (toolchain MSVC) i Visual Studio Build Tools.

```powershell
cargo build --release
```

Pliki exe pojawią się w `target\release`. Testy uruchamia `cargo test`.

Wydanie z instalatorem i zipem buduje skrypt:

```powershell
powershell -ExecutionPolicy Bypass -File package.ps1
```

Skrypt uruchamia testy programu i instalatora, a wynik zapisuje w `dist\`.
Instalator jest osobnym projektem w `installer\`, do którego skrypt wbudowuje gotowe pliki exe (zmienna `DEEPCTL_PAYLOAD`).
Wersja w `installer\Cargo.toml` musi być taka sama jak w `Cargo.toml`.

Struktura kodu:

| ścieżka | zawartość |
|---|---|
| `src/protocol.rs` | układ pakietu i tryby ekranu |
| `src/device.rs` | wyszukiwanie ekranu i zapis HID z ponownym łączeniem |
| `src/rotation.rs` | rotacja kroków i symulacja osi czasu |
| `src/sensors.rs` | źródła odczytów: LHM, zapasowe, automatyczne |
| `src/lhm.rs` | wyszukanie i konfiguracja LibreHardwareMonitor |
| `src/pawnio.rs`, `src/helper.rs` | odczyt CPU przez PawnIO i pomocnik `127.0.0.1:8086` |
| `src/task.rs` | zadania Harmonogramu z UAC |
| `src/bin/deepctl-app/` | aplikacja z oknem (egui): konfigurator, zasobnik, ikony temperatur, języki |
| `installer/` | instalator i wersja portable |

## Ograniczenia

- Tryby PSU i wyłączanie ekranu nie są obsługiwane. Bajty dla nich nie są jeszcze rozpoznane.
- Tylko Windows. Na Linuksie użyj [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux).
- Pliki nie są podpisane cyfrowo.

## Licencja

Kod projektu jest na licencji **MIT** (zobacz [LICENSE](LICENSE)).

Składniki zewnętrzne:

- **Moduły PawnIO**: w `deepctl-sensors.exe` są wbudowane niezmienione, podpisane moduły `IntelMSR.bin` i `AMDFamily17.bin`
  z [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) w wersji 0.2.12. Ich licencja to LGPL-2.1, a tekst licencji jest
  w [assets/pawnio/COPYING](assets/pawnio/COPYING). Kod źródłowy modułów jest w tamtym repozytorium.
  Sam sterownik [PawnIO](https://pawnio.eu/) instaluje się osobno.
- **LibreHardwareMonitor** (MPL-2.0) nie jest dołączony. Pobierasz go samodzielnie.
- **Protokół ekranu**: układ pakietu pochodzi z opisu „CH Series 2nd Generation” w projekcie
  [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux) (GPL-3.0).
  Kod tutaj napisano od nowa na podstawie tamtej dokumentacji.
- Biblioteki Rust (egui/eframe, hidapi, tray-icon, serde, toml, sysinfo, clap i inne) mają własne licencje,
  zwykle MIT lub Apache-2.0. Pełna lista jest w `Cargo.lock`.
