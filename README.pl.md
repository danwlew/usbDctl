# usbdctl: ekrany obudowy Trofeo Vision i DeepCool w jednej aplikacji

[English](README.md) · **Polski**

Jeden program steruje dwoma rodzajami ekranów naraz. Nie potrzebuje do tego programów producentów.

🎮 **Pokazuje też FPS w grach, czego programy producentów nie potrafią.** FPS, 1% low, czas klatki i GPU Busy trafiają na panel Thermalright, na nakładkę OSD, a nawet na segmentowy ekran DeepCool. Ani TRCC, ani program DeepCool nie pokazują liczby klatek.

| Ekran | USB | Sterownik w Windows | Zastępuje |
|---|---|---|---|
| Thermalright Trofeo Vision 6.86" 1280x480 | `0416:5302` (HID) | wbudowany | TRCC |
| Thermalright Trofeo Vision 9.16" 1920x462 | `0416:5408` / `0416:5409` (bulk) | WinUSB przez [Zadig](https://zadig.akeo.ie/) (Options → List All Devices → USBDISPLAY) | TRCC |
| DeepCool CH270 / CH170 / CH690 DIGITAL | `3633:0016` / `0013` / `001b` (HID) | wbudowany | DeepCool DIGITAL |

### Funkcje beta

Te ekrany obsługujemy **według publicznej dokumentacji protokołów**, bez testu na sprzęcie. Aplikacja oznacza je jako *beta*. Jeśli masz taki ekran, [zgłoś](https://github.com/danwlew/usbDctl/issues), czy działa.

- **DeepCool:**
  - AK400 / AK500 / AK500S / AK620 DIGITAL (+ SE), AG400 / AG620, LS520 SE / LS720 SE;
  - CH360 / CH560 / CH650 DIGITAL, MORPHEUS;
  - LD240 / LD360, AK400 / AK500 / AK620 DIGITAL PRO;
  - LQ240 / LQ360, ASSASSIN IV VC VISION, AK G2 / AK700 DIGITAL NYX;
  - LP240 / LP360 (matryca 14×14), CH510 MESH DIGITAL.
- **Thermalright LCD:**
  - inne panele na `0416:5302` niż 6,86" (Frozen Warframe SE, Assassin Spirit 120 Vision…);
  - panele „ChiZhu” `87AD:70DB` (Grand Vision, Mjolnir / Hyper / Peerless Vision 360, Wonder Vision Pro, Frozen Warframe Pro, Levita Vision, AI HydroNous R1…);
  - panele F5 `0416:5406`, `0418:5303`, `0418:5304`.
  - Panele bulk potrzebują sterownika WinUSB przez Zadig.
- Krok gry działa też na ekranach beta DeepCool: ekrany jednej liczby pokazują FPS (z symbolem %), pozostałe pola gry wybrane w aplikacji.
- Nowe tryby rotacji dla ekranów jednej liczby: `cpu_usage`, `gpu_usage`, `cpu_power`. Opcjonalny alarm przy CPU ≥ 90 °C (AK, AG, LS).
- Jeszcze nie: chłodzenia Thermalright z cyframi LED (`0416:8001`, np. Peerless Assassin / Phantom Spirit 120 DIGITAL) i ekrany Thermalright działające jak pamięć USB (`87CD:70DB`, `0402:3922`).

Program powstał z połączenia projektów **trofeo** (panel Trofeo Vision) i **deepctl** (ekran DeepCool). Ich historia jest w tym repozytorium.

Oba ekrany korzystają z tych samych odczytów, a czujniki są czytane raz. Jeśli któregoś ekranu nie ma, program go pomija i czeka, aż zostanie podłączony.

**Zamknij TRCC, `USBLCDNEW.exe` i program DeepCool.** Inaczej dwa programy będą walczyć o ekran.

## Instalacja

Uruchom `usbdctl-setup-<wersja>.exe`. Instalator nie wymaga uprawnień administratora i działa w dwóch trybach:

- **Instalacja:** pliki trafiają domyślnie do `C:\usbdctl`. Dostajesz skrót w Menu Start, wpis w „Aplikacje zainstalowane” i opcjonalnie autostart.
  - Instalacja ze starego miejsca (`%LOCALAPPDATA%\Programs\usbdctl`, wersje do 0.4.1) przenosi się do `C:\usbdctl` razem z ustawieniami i presetami. Pomocnika administratora włącz potem ponownie w aplikacji.
- **Portable:** same pliki w dowolnym folderze. Program niczego nie zapisuje w systemie.

### Przejście z trofeo i deepctl

- **Instalator** wykrywa zainstalowane trofeo i deepctl (także stare „deepcool-ctl”).
  - Przy instalacji przenosi ich ustawienia do nowego `config.toml`: układ panelu z trofeo, a rotację, jednostkę i wentylator z deepctl jako sekcję `[deepcool]`. Przenosi też `gui.toml` z trofeo.
  - Obok każdego starego programu jest przycisk „Odinstaluj”. Stare programy działające razem z usbdctl walczyłyby o ekrany.
- **Aplikacja** robi to samo przy pierwszym uruchomieniu, jeśli nie ma jeszcze `config.toml`.
- **Kopie portable** przeniesiesz poleceniem:
  ```
  usbdctl migrate --trofeo C:\Tools\trofeo --deepctl C:\Tools\deepctl
  ```

Zadania w tle ze starych programów („trofeo LibreHardwareMonitor”, „deepctl czujniki CPU”) usuwają ich deinstalatory. W usbdctl włączasz je ponownie jednym kliknięciem.

## Aplikacja (`usbdctl-app.exe`)

Na górze okna są dwie zakładki: **Trofeo Vision** i **DeepCool**. Kropka obok nazwy pokazuje stan ekranu:

- zielona: ekran działa;
- szara: ekran nie jest podłączony;
- czerwona: błąd.

Panel po prawej (ustawienia ogólne, czujniki, nakładka OSD, FPS, aplikacja) jest wspólny dla obu ekranów.

- **Zasobnik:** zamknięcie okna chowa je do zasobnika. Opcjonalnie są tam też ikony z temperaturą CPU i GPU.
- **Autostart** z Windows.
- **Język:** polski albo angielski.
- **Zapisz:** oba ekrany przełączają się na nowe ustawienia w ciągu sekundy.

Ustawienia są w plikach `config.toml` (oba ekrany) i `gui.toml` (aplikacja) obok programu.

### Zakładka Trofeo Vision

- **Podgląd panelu na żywo z siatką kafelków.**
  - Kliknięcie wybiera kafelek.
  - Przeciąganie przesuwa kafelek, a przeciągnięcie żółtego rogu zmienia jego rozmiar.
  - Klawisz Delete usuwa zaznaczony kafelek.
- **Ustawienia kafelka:** rodzaj, tytuł, kolor, elementy do pokazania, czujnik LHM.
- **Strony:** każda strona ma własną siatkę (kolumny × wiersze), tło i czas wyświetlania. Przy kilku stronach panel przełącza je po kolei.

### Zakładka DeepCool

Ekran DeepCool jest segmentowy: pokazuje liczby w jednym z trybów. Program przełącza tryby według rotacji.

> [!TIP]
> **FPS na ekranie DeepCool.** Ekran nie ma trybu FPS, a program DeepCool pokazuje tylko CPU i GPU. usbdctl pożycza sekcję PSU i wyświetla w niej FPS, 1% low, czas klatki i GPU Busy, dopóki działa gra.

| Tryb | Co pokazuje |
|---|---|
| `cpu` | temperatura, moc, użycie i zegar CPU |
| `cpu_fan` | temperatura, moc i użycie CPU oraz obroty wentylatora |
| `gpu` | temperatura, moc, użycie i zegar GPU |
| `fps` | gra, w sekcji PSU; co trafia w które pole, wybierasz w aplikacji |
| `test` | wszystkie segmenty |

- **Rotacja:** dowolna kolejność kroków, każdy z własnym czasem.
  - Krok może mieć próg obciążenia, np. GPU tylko wtedy, gdy użycie GPU wynosi co najmniej 20 %. Kiedy obciążenie spada, ekran od razu wraca do CPU.
- **Tryb `fps`:** pokazuje się tylko wtedy, gdy PresentMon mierzy grę (*FPS w grach* w panelu po prawej). Po zamknięciu gry rotacja od razu przechodzi dalej.
  - Każde z czterech pól sekcji PSU (°C, W, %, RPM — od góry, jak na ekranie) może pokazać: FPS, FPS 1% low, czas klatki [ms], GPU Busy [ms], GPU Busy [% czasu klatki], aktualną godzinę albo nic. Pole z godziną pokazuje ją jako GGMM (21:34 → 2134) na każdym kroku, nie tylko w grze: zegar w wierszu PSU.
  - Domyślnie: °C = 1% low, W = FPS, % = GPU Busy, RPM = czas klatki.
  - Ekran zostawia swoje napisy (°C, W, %, RPM). Pola W i RPM pokazują liczby całkowite, pole % — 0–100.
  - GPU Busy wymaga pomocnika administratora (niżej). GPU Busy bliskie czasowi klatki (≈100 %) znaczy, że grę ogranicza karta graficzna.
- **Podgląd najbliższej minuty:** oś czasu dla bieżących odczytów albo dla obciążenia ustawionego suwakami.
- **„Co trafia na ekran”:** wartości, które ekran dostaje właśnie teraz.
- **Wentylator CPU:**
  - wybierz konkretny czujnik obrotów z LHM (pompa, wentylator płyty, karty graficznej);
  - albo podaj fragment nazwy czujnika.
- **°C / °F** i częstotliwość odświeżania.

#### Swobodne elementy

Na każdej stronie możesz kłaść elementy w dowolnym miejscu, nad kafelkami albo zamiast nich. Służy do tego „Dodaj element” pod podglądem.

| Element | Możliwości |
|---|---|
| Wskaźnik okrągły | łuk 270°, gradient, kolory ostrzegawcze |
| Wskaźnik słupkowy | pasek z gradientem, tekst nad paskiem albo w pasku |
| Wykres | historia odczytu, wygładzona linia |
| Zegar analogowy | tarcza z kreskami, cyframi albo cyframi rzymskimi, płynny sekundnik |
| Zegar cyfrowy / data | dowolny format daty i godziny |
| Tekst | napis albo odczyt (`{}` zastępuje wartość) |
| Prostokąt | kolor albo gradient, zaokrąglenie, matowe szkło |
| Obraz / GIF | obraz statyczny albo animowany GIF |

Każdy element może pokazywać dowolny odczyt z Windows albo z LHM i używać dowolnej czcionki zainstalowanej w Windows.

#### Edycja

| Działanie | Jak |
|---|---|
| Zaznaczanie wielu elementów | Ctrl+klik |
| Wyrównywanie i rozkładanie | przyciski na pasku nad podglądem |
| Cofnij / Ponów | Ctrl+Z / Ctrl+Y |
| Kopiuj / Wklej / Duplikuj | Ctrl+C / Ctrl+V / Ctrl+D |
| Przesuwanie o 1 px / 10 px | strzałki / Shift+strzałki |

**Linie pomocnicze:**
- przyciąganie do innych elementów i do symetrii względem środka płótna;
- siatka z przyciąganiem;
- Alt podczas przeciągania wyłącza przyciąganie.

**Presety:** wbudowane i Twoje, z miniaturami. Import z JSON przyjmuje presety i strony usbdctl/trofeo oraz motywy Thermal-Engine. Bieżącą stronę możesz też wyeksportować do JSON.

#### Skórki i animacja

**Skórki:** Nowoczesna, Klasyczna, Jasna, Północ, Neon, Retro, Mosiądz, Antyczna oraz nowe: **Pip-Boy** (zielony terminal z liniami), **Vegas** (żarówki i złoto), **Material Design**, **Windows 2000** i **KDE Plasma**.

| | |
|---|---|
| ![Pip-Boy](docs/img/skin-pipboy.png) | ![Vegas](docs/img/skin-vegas.png) |
| ![Material Design](docs/img/skin-material.png) | ![Windows 2000](docs/img/skin-win2000.png) |
| ![KDE Plasma](docs/img/skin-plasma.png) | |

**Własne skórki.** Obok listy skórek są przyciski **Eksportuj…**, **Importuj…** i **Folder**:
- *Eksportuj* zapisuje wybraną skórkę do pliku TOML ze wszystkimi ustawieniami (kolory, czcionka, tekstury, ramki, żarówki, fosfor…). Zmień go w dowolnym edytorze tekstu, razem z `name`.
- *Importuj* sprawdza plik, kopiuje go do folderu `skins` obok programu i wybiera. Własne skórki mają na liście ★. Tak samo przekazujesz je innym.
- Wystarczą pola, które chcesz zmienić. Reszta pochodzi z `based_on`:

```toml
name = "Bursztynowy terminal"
based_on = "pipboy"
phosphor = "#ffb000"
```

Z wiersza poleceń: `usbdctl skin list`, `usbdctl skin export moja.toml --skin vegas`, `usbdctl skin import moja.toml --select`.


**Klatki/s** (domyślnie 10) wpływają na płynność wskaźników, sekundnika i GIF-ów. Panel 9,16" przyjmuje około 12 klatek/s, co pokazuje polecenie `usbdctl bench`. Statyczne strony program rysuje ponownie tylko przy nowym odczycie.

#### Kafelki

| Rodzaj | Co pokazuje |
|---|---|
| `cpu` | utylizacja, moc, temperatura, GHz, paski aktywnych wątków, wykres |
| `gpu` | utylizacja, moc, temperatura, wykres, pamięć dedykowana / współdzielona / razem |
| `memory` | zajęta pamięć RAM |
| `disks` | aktywność każdego dysku |
| `network` | odbieranie i wysyłanie (wybór karty sieciowej) |
| `frequency` | zegar CPU i GPU |
| `clock` | godzina i data |
| `hostname` | nazwa komputera i czas pracy |
| `sensor` | dowolny czujnik LibreHardwareMonitor (np. obroty wentylatora, napięcie) |

## Odczyty

Większość danych program bierze z Windows, tak jak Menedżer zadań, i nie potrzebuje do tego uprawnień administratora: obciążenie, pamięć, dyski, sieć, GPU z temperaturą i zegarem.

Temperaturę i moc CPU, moc GPU, obroty wentylatorów oraz dowolne czujniki podaje [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor).

Żeby go podłączyć, w aplikacji wybierz *Ustawienia ogólne → Wskaż LibreHardwareMonitor.exe → Skonfiguruj i uruchom LHM*. Program wtedy:

- włączy serwer WWW LHM (dostępny tylko na tym komputerze);
- ustawi autostart LHM z uprawnieniami administratora.

Zapyta o zgodę raz, w oknie UAC.

### Pomocnik administratora: PawnIO i GPU Busy

`usbdctl-sensors.exe` działa z uprawnieniami administratora i daje:

- temperaturę i moc CPU przez sterownik [PawnIO](https://pawnio.eu/), gdy LHM nie działa (bez obrotów wentylatorów);
- GPU Busy w grach: PresentMon śledzi kartę graficzną tylko z uprawnieniami administratora.

1. Do odczytu CPU zainstaluj PawnIO. Nowy LHM mógł go już zainstalować. Dla samego GPU Busy PawnIO nie jest potrzebne.
2. W sekcji czujników kliknij „Włącz pomocnika administratora”.
   - Program zapyta raz o zgodę administratora.
   - Utworzy zadanie *„usbdctl CPU sensors (PawnIO)”*, które przy logowaniu uruchamia `usbdctl-sensors.exe` z uprawnieniami.
3. Pomocnik podaje odczyty tylko na tym komputerze (`127.0.0.1:8086`). Gdy *FPS w grach* jest włączone, sam uruchamia PresentMon, a aplikacja nie startuje wtedy własnego.

Obsługiwane procesory:

- Intel;
- AMD Ryzen 1000–9000 (rodziny 17h–1Ah).

Bez LHM i bez PawnIO temperatura CPU pochodzi z czujnika ACPI.

### Kilka kart graficznych i wybór czujników

- Domyślnie ekrany pokazują kartę z największą pamięcią dedykowaną (karta graficzna przed zintegrowaną).
- W sekcji *Karta graficzna i czujniki* wybierzesz inną kartę i wskażesz, który czujnik LHM daje temperaturę, moc i zegar CPU/GPU (`[sensors]` w `config.toml`).
- Krok `gpu` na DeepCool może mieć własną kartę (`gpu = "RTX"`); kilka takich kroków to sekwencja multi-GPU.
- Gdy sterownik nie podaje Windows temperatury karty, program bierze ją z LibreHardwareMonitor.

## `config.toml`

Plik leży obok programu. Zmiany zapisane ręcznie działają od razu, bo program sam przeładowuje plik.

Ustawienia panelu Trofeo Vision są na górze pliku, a strony w blokach `[[page]]`.

Ekran DeepCool ma własną sekcję:

```toml
[deepcool]
enabled = true            # false = nie ruszaj ekranu DeepCool
interval_ms = 1000        # 200-10000
fahrenheit = false
cpu_fan_match = "cpu"     # fragment nazwy wentylatora w LHM
cpu_fan_sensor = ""       # konkretny czujnik (usbdctl deepcool); puste = według cpu_fan_match

[deepcool.game]           # pola sekcji PSU w kroku fps:
power = "fps"             # none | fps | low1 | frametime | gpu_busy | gpu_busy_pct
temp = "low1"
usage = "gpu_busy"
fan = "frametime"

[[deepcool.step]]
mode = "cpu"              # cpu | cpu_fan | gpu | fps | test
seconds = 10

[[deepcool.step]]
mode = "gpu"
seconds = 10
min_usage = 20            # tylko gdy użycie GPU (dla gpu/fps; dla innych kroków: CPU) >= 20 %

[[deepcool.step]]
mode = "fps"              # tylko w grze; wymaga game_fps = true
seconds = 10
```

## Wiersz poleceń (`usbdctl.exe`)

```
usbdctl run                      # oba ekrany według config.toml (bez okna)
usbdctl list                     # wykryte panele Trofeo Vision i ekrany DeepCool
usbdctl deepcool                 # odczyty dla DeepCool, wentylatory z identyfikatorami, pakiet
usbdctl deepcool gpu -s 10       # jeden tryb DeepCool przez 10 s (cpu, cpu_fan, gpu, fps, test)
usbdctl migrate [--trofeo DIR] [--deepctl DIR]   # ustawienia ze starych programów
usbdctl preview out.png          # podgląd strony panelu do pliku PNG
usbdctl sensors [--lhm]          # odczyty / lista czujników LHM z identyfikatorami
usbdctl show obraz.gif           # obraz albo animacja na panelu zamiast statystyk
usbdctl import motyw.json        # strona z JSON (usbdctl/trofeo albo Thermal-Engine) jako preset
usbdctl bench                    # ile klatek/s przyjmuje panel
usbdctl info                     # dane z panelu
```

Ekranami może sterować tylko jeden proces naraz. Jeśli działa aplikacja, `usbdctl run` czeka, aż się zamknie.

## Pliki programu

| Plik | Do czego |
|---|---|
| `usbdctl-app.exe` | główna aplikacja: steruje ekranami, ma okno ustawień, zasobnik i autostart |
| `usbdctl.exe` | wersja konsolowa |
| `usbdctl-sensors.exe` | pomocnik administratora (PawnIO, GPU Busy), uruchamiany przez zadanie |
| `config.toml`, `gui.toml` | ustawienia |
| `usbdctl.lock` | blokada „jeden proces naraz” |

## Rozwiązywanie problemów

| Objaw | Co zrobić |
|---|---|
| DeepCool: „nie podłączony” | Sprawdź, czy kabel USB obudowy jest w złączu USB 2.0 na płycie głównej. `usbdctl list` powinien pokazać ekran. |
| DeepCool: „cannot open the DeepCool display” | Ekran zajmuje program DeepCool. Zamknij go, także w zasobniku. |
| Panel 9,16": „cannot open USB 0416:5408” | Zainstaluj WinUSB przez Zadig i zamknij TRCC. |
| Brak temperatury i mocy CPU | Uruchom LHM albo włącz PawnIO, jak w sekcji [Odczyty](#odczyty). |
| Brak obrotów wentylatora | Obroty podaje tylko LHM. Wybierz czujnik w zakładce DeepCool. |
| SmartScreen blokuje uruchomienie | *Więcej informacji → Uruchom mimo to* (pliki nie są podpisane). |

## Budowanie

```powershell
cargo build --release                                     # program
powershell -ExecutionPolicy Bypass -File package.ps1      # dist\usbdctl-setup-<ver>.exe i paczka portable
```

## Protokoły

- **Trofeo Vision:** protokół pochodzi z [thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux), czyli z analizy `USBLCDNEW.dll` z TRCC. Został sprawdzony z [thermalright-lcd-control](https://github.com/rejeb/thermalright-lcd-control). Szczegóły są w `src/device/`.
- **DeepCool:** układ 64-bajtowego raportu HID opiera się na mapie z [deepcool-digital-linux](https://github.com/Nortank12/deepcool-digital-linux). Kod napisano od nowa, szczegóły są w `src/deepcool/protocol.rs`.
- **PawnIO:** moduły IntelMSR i AMDFamily17 z PawnIO.Modules (LGPL-2.1, `assets/pawnio/COPYING`).

Projekt nie jest powiązany z Thermalright ani z DeepCool. Nazwy są znakami towarowymi ich właścicieli.

## Licencja

MIT, zobacz [LICENSE](LICENSE).
