# trofeo — sterowanie Thermalright Trofeo Vision bez TRCC

Obsługiwane panele:

| Panel | USB | Sterownik w Windows |
|---|---|---|
| Trofeo Vision 6.86" 1280x480 | `0416:5302` (HID) | wbudowany, nic nie trzeba instalować |
| Trofeo Vision 9.16" 1920x462 | `0416:5408` / `0416:5409` (bulk) | WinUSB przez [Zadig](https://zadig.akeo.ie/) (Options → List All Devices) |

**Przed uruchomieniem zamknij TRCC i `USBLCDNEW.exe`.** Inaczej oba programy będą walczyć o ekran.

## Budowanie

```powershell
cargo build --release
```

Plik wynikowy: `target\release\trofeo.exe`.

## Użycie

```powershell
trofeo list                          # wykryte panele
trofeo info                          # handshake: PM/SUB, rozdzielczość, serial
trofeo stats                         # statystyki CPU/GPU/RAM na żywo (zamiennik TRCC)
trofeo stats --background tapeta.jpg # statystyki na tle obrazka
trofeo show obraz.png --fit contain  # obraz statyczny
trofeo show anim.gif --speed 1.5     # animowany GIF w pętli
```

Opcje wspólne:

- `--rotate 0|90|180|270`: orientacja montażu. Jeśli obraz jest do góry nogami, użyj `--rotate 180`.
- `--brightness 0-100`: jasność ustawiana programowo.
- `--font plik.ttf`: własna czcionka.
- `--preview out.png [--preview-panel 9.16]`: renderuje do pliku PNG zamiast na urządzenie.

Program działa do Ctrl+C. Gdy panel zostanie odłączony albo komputer przejdzie w uśpienie, program sam łączy się ponownie. Panel wraca do logo, jeśli przestanie dostawać klatki, dlatego program cały czas je wysyła.

## Temperatury

Windows nie udostępnia temperatur CPU/GPU zwykłym programom. Dlatego temperatury, obciążenie GPU, zegar i pobór mocy CPU są pobierane z [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor):

1. Uruchom LHM jako administrator.
2. Włącz Options → Remote Web Server → Run (port 8085).

Inny adres podasz przez `--lhm-url`. Bez LHM ekran pokazuje tylko obciążenie CPU i RAM.

## Protokół

Protokół został przejęty z [thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux), czyli z dekompilacji `USBLCDNEW.dll` z TRCC, i sprawdzony z [thermalright-lcd-control](https://github.com/rejeb/thermalright-lcd-control). Szczegóły są w komentarzach w `src/device/`.
