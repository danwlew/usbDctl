# trofeo — ekran Thermalright Trofeo Vision bez TRCC

Program wyświetla na panelu Trofeo Vision statystyki w stylu Menedżera zadań: CPU, GPU, pamięć, dyski, sieć, częstotliwości, zegar i dowolne czujniki LibreHardwareMonitor. Układ kafelków ustawiasz myszą w aplikacji.

| Panel | USB | Sterownik w Windows |
|---|---|---|
| Trofeo Vision 6.86" 1280x480 | `0416:5302` (HID) | wbudowany |
| Trofeo Vision 9.16" 1920x462 | `0416:5408` / `0416:5409` (bulk) | WinUSB przez [Zadig](https://zadig.akeo.ie/) (Options → List All Devices → USBDISPLAY) |

**Zamknij TRCC i `USBLCDNEW.exe`.** Inaczej oba programy będą walczyć o ekran.

## Instalacja

Uruchom `trofeo-setup-<wersja>.exe`. Instalator nie wymaga uprawnień administratora i działa w dwóch trybach:

- **Instalacja:** pliki trafiają do `%LOCALAPPDATA%\Programs\trofeo`. Dostajesz skrót w Menu Start, wpis w „Aplikacje zainstalowane” i opcjonalnie autostart.
- **Portable:** same pliki w dowolnym folderze. Program niczego nie zapisuje w systemie.

## Aplikacja (`trofeo-app.exe`)

- **Podgląd panelu na żywo z siatką kafelków.**
  - Kliknięcie wybiera kafelek.
  - Przeciąganie przesuwa kafelek, a przeciągnięcie żółtego rogu zmienia jego rozmiar.
  - Klawisz Delete usuwa zaznaczony kafelek.
- **Ustawienia kafelka:** rodzaj, tytuł, kolor, elementy do pokazania, czujnik LHM.
- **Strony:** każda strona ma własną siatkę (kolumny × wiersze), tło i czas wyświetlania. Przy kilku stronach panel przełącza je po kolei.
- **Zapisz:** panel przełącza się na nowy układ w ciągu sekundy.
- **Zasobnik:** zamknięcie okna chowa je do zasobnika. Opcjonalnie są tam też ikony z temperaturą CPU i GPU.
- **Autostart** z Windows.
- **Język:** polski albo angielski.

Ustawienia są w plikach `config.toml` (układ panelu) i `gui.toml` (aplikacja) obok programu.

### Swobodne elementy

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

### Edycja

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

**Presety:** wbudowane i Twoje, z miniaturami. Import z JSON przyjmuje presety i strony trofeo oraz motywy Thermal-Engine. Bieżącą stronę możesz też wyeksportować do JSON.

### Skórki i animacja

**Skórki:** Nowoczesna, Klasyczna, Jasna, Północ, Neon i Retro.

**Klatki/s** (domyślnie 10) wpływają na płynność wskaźników, sekundnika i GIF-ów. Panel 9,16" przyjmuje około 12 klatek/s, co pokazuje polecenie `trofeo bench`. Statyczne strony program rysuje ponownie tylko przy nowym odczycie.

### Kafelki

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

Temperaturę i moc CPU, moc GPU oraz czujniki podaje [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor). W aplikacji wybierz *Ustawienia ogólne → Wskaż LibreHardwareMonitor.exe → Skonfiguruj i uruchom LHM*. Program włączy wtedy serwer WWW LHM (tylko na tym komputerze) i ustawi jego autostart z uprawnieniami administratora. Zapyta o zgodę raz, w oknie UAC.

Bez LHM temperatura CPU pochodzi z czujnika ACPI.

## Wiersz poleceń (`trofeo.exe`)

```
trofeo run                      # panel według config.toml (bez okna)
trofeo preview out.png          # podgląd strony do pliku PNG
trofeo sensors [--lhm]          # odczyty / lista czujników LHM z identyfikatorami
trofeo show obraz.gif           # obraz albo animacja zamiast statystyk
trofeo import motyw.json        # strona z JSON (trofeo albo Thermal-Engine) jako preset
trofeo bench                    # ile klatek/s przyjmuje panel
trofeo list | info              # wykryte panele / dane z panelu
```

Panelem może sterować tylko jeden proces naraz. Jeśli działa aplikacja, `trofeo run` czeka, aż się zamknie.

## Budowanie

```powershell
cargo build --release                                     # program
powershell -ExecutionPolicy Bypass -File package.ps1      # dist\trofeo-setup-<ver>.exe i paczka portable
```

## Protokół

Protokół panelu pochodzi z [thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux), czyli z analizy `USBLCDNEW.dll` z TRCC, i został sprawdzony z [thermalright-lcd-control](https://github.com/rejeb/thermalright-lcd-control). Szczegóły są w komentarzach w `src/device/`.
