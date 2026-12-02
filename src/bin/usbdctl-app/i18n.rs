//! UI strings, Polish and English.

use serde::{Deserialize, Serialize};
use usbdctl::config::Kind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    Pl,
    En,
}

pub struct T {
    pub window_title: &'static str,
    pub tray_tip: &'static str,
    pub tray_show: &'static str,
    pub tray_quit: &'static str,

    pub connected: &'static str,
    pub waiting: &'static str,
    pub stopped: &'static str,
    pub restart: &'static str,

    pub save: &'static str,
    pub revert: &'static str,
    pub defaults: &'static str,
    pub unsaved: &'static str,
    pub saved: &'static str,
    pub loaded: &'static str,
    pub save_failed: &'static str,

    pub pages: &'static str,
    pub add_page: &'static str,
    pub delete_page: &'static str,
    pub page_name: &'static str,
    pub page_seconds: &'static str,
    pub page_seconds_hint: &'static str,
    pub grid: &'static str,
    pub columns: &'static str,
    pub rows: &'static str,
    pub background: &'static str,
    pub background_hint: &'static str,
    pub clear: &'static str,

    pub editor_hint: &'static str,
    pub add_tile: &'static str,
    pub add: &'static str,
    pub no_free_cell: &'static str,
    pub overlap: &'static str,

    pub tile: &'static str,
    pub no_tile: &'static str,
    pub kind: &'static str,
    pub title: &'static str,
    pub color: &'static str,
    pub reset: &'static str,
    pub position: &'static str,
    pub size: &'static str,
    pub show: &'static str,
    pub defaults_short: &'static str,
    pub delete_tile: &'static str,
    pub duplicate: &'static str,
    pub sensor: &'static str,
    pub sensor_search: &'static str,
    pub sensor_none: &'static str,
    pub sensor_needs_lhm: &'static str,
    pub scale_max: &'static str,
    pub auto: &'static str,
    pub adapter: &'static str,
    pub adapter_first: &'static str,

    pub general: &'static str,
    pub refresh: &'static str,
    pub rotation: &'static str,
    pub brightness: &'static str,
    pub lhm_url: &'static str,
    pub font: &'static str,
    pub font_hint: &'static str,
    pub lhm_ok: &'static str,
    pub lhm_missing: &'static str,
    pub lhm_download: &'static str,

    pub application: &'static str,
    pub language: &'static str,
    pub autostart: &'static str,
    pub close_to_tray: &'static str,
    pub open_folder: &'static str,
    pub browse: &'static str,
    pub style: &'static str,
    pub lhm_section: &'static str,
    pub lhm_not_found: &'static str,
    pub lhm_pick: &'static str,
    pub lhm_task_on: &'static str,
    pub lhm_task_off: &'static str,
    pub lhm_config_off: &'static str,
    pub lhm_setup: &'static str,
    pub lhm_setup_hint: &'static str,
    pub lhm_remove: &'static str,
    pub lhm_run: &'static str,
    pub lhm_busy: &'static str,
    pub lhm_done: &'static str,
    pub lhm_failed: &'static str,
    pub lhm_remote: &'static str,
    pub tray_temps: &'static str,
    pub tray_temps_hint: &'static str,
    pub no_reading: &'static str,
}

pub static PL: T = T {
    window_title: "usbdctl - Trofeo Vision + DeepCool",
    tray_tip: "usbdctl - ekrany Trofeo Vision i DeepCool",
    tray_show: "Pokaż okno",
    tray_quit: "Zakończ",

    connected: "Panel połączony",
    waiting: "Czekam na panel",
    stopped: "Sterownik zatrzymany",
    restart: "Uruchom ponownie",

    save: "Zapisz",
    revert: "Cofnij",
    defaults: "Domyślne",
    unsaved: "Niezapisane zmiany - panel pokazuje zapisany układ",
    saved: "Zapisano - panel przeładuje ustawienia",
    loaded: "Wczytano ustawienia",
    save_failed: "Nie zapisano",

    pages: "Strony",
    add_page: "+ Strona",
    delete_page: "Usuń stronę",
    page_name: "Nazwa",
    page_seconds: "Czas [s]",
    page_seconds_hint: "Przy kilku stronach panel przełącza je po kolei.",
    grid: "Siatka",
    columns: "kolumny",
    rows: "wiersze",
    background: "Tło",
    background_hint: "Ścieżka do obrazka (PNG/JPG); puste = ciemne tło",
    clear: "Wyczyść",

    editor_hint: "Kliknij kafelek, by go wybrać. Przeciągnij, by przesunąć; przeciągnij róg, by zmienić rozmiar.",
    add_tile: "Dodaj kafelek",
    add: "Dodaj",
    no_free_cell: "Brak wolnego pola - powiększ siatkę albo zmniejsz kafelek.",
    overlap: "Kafelki nachodzą na siebie (zaznaczone na czerwono).",

    tile: "Kafelek",
    no_tile: "Wybierz kafelek w podglądzie.",
    kind: "Rodzaj",
    title: "Tytuł",
    color: "Kolor",
    reset: "Domyślny",
    position: "Pozycja (kol., wiersz)",
    size: "Rozmiar (szer., wys.)",
    show: "Pokazuj",
    defaults_short: "Domyślne",
    delete_tile: "Usuń kafelek",
    duplicate: "Duplikuj",
    sensor: "Czujnik",
    sensor_search: "Szukaj...",
    sensor_none: "(nie wybrano)",
    sensor_needs_lhm: "Lista czujników wymaga działającego LibreHardwareMonitor.",
    scale_max: "Skala wykresu",
    auto: "auto",
    adapter: "Karta sieciowa",
    adapter_first: "(pierwsza podłączona)",

    general: "Ustawienia ogólne",
    refresh: "Odświeżanie [ms]",
    rotation: "Obrót [°]",
    brightness: "Jasność [%]",
    lhm_url: "Adres LHM",
    font: "Czcionka",
    font_hint: "Plik TTF/OTF; puste = Segoe UI",
    lhm_ok: "LibreHardwareMonitor działa",
    lhm_missing: "LibreHardwareMonitor nie odpowiada - temperatura CPU z ACPI, brak mocy i czujników LHM.",
    lhm_download: "Pobierz LHM",

    application: "Aplikacja",
    language: "Język",
    autostart: "Uruchamiaj z Windows (w zasobniku)",
    close_to_tray: "Zamknięcie okna chowa do zasobnika",
    open_folder: "Otwórz folder programu",
    browse: "Wybierz…",
    style: "Styl",
    lhm_section: "LibreHardwareMonitor",
    lhm_not_found: "LibreHardwareMonitor.exe: nie znaleziono w folderze programu",
    lhm_pick: "Wskaż LibreHardwareMonitor.exe…",
    lhm_task_on: "Autostart LHM: ustawiony",
    lhm_task_off: "Autostart LHM: nie ustawiony",
    lhm_config_off: "Serwer WWW LHM nie jest jeszcze włączony w jego ustawieniach.",
    lhm_setup: "Skonfiguruj i uruchom LHM",
    lhm_setup_hint: "Włącza serwer WWW LHM (tylko na tym komputerze), dodaje autostart z uprawnieniami administratora i uruchamia LHM. Jedno pytanie UAC; działający LHM zostanie zrestartowany.",
    lhm_remove: "Usuń autostart LHM",
    lhm_run: "Uruchom LHM",
    lhm_busy: "Czekam na zgodę administratora (UAC)…",
    lhm_done: "Gotowe.",
    lhm_failed: "Nie udało się",
    lhm_remote: "Adres LHM wskazuje inny komputer - nie zarządzam LHM.",
    tray_temps: "Temperatury w zasobniku",
    tray_temps_hint: "Osobne ikony z temperaturą CPU i GPU obok ikony programu.",
    no_reading: "brak odczytu",
};

pub static EN: T = T {
    window_title: "usbdctl - Trofeo Vision + DeepCool",
    tray_tip: "usbdctl - Trofeo Vision and DeepCool displays",
    tray_show: "Show window",
    tray_quit: "Quit",

    connected: "Panel connected",
    waiting: "Waiting for the panel",
    stopped: "Driver stopped",
    restart: "Restart",

    save: "Save",
    revert: "Revert",
    defaults: "Defaults",
    unsaved: "Unsaved changes - the panel shows the saved layout",
    saved: "Saved - the panel reloads the settings",
    loaded: "Settings loaded",
    save_failed: "Not saved",

    pages: "Pages",
    add_page: "+ Page",
    delete_page: "Delete page",
    page_name: "Name",
    page_seconds: "Time [s]",
    page_seconds_hint: "With several pages the panel cycles through them.",
    grid: "Grid",
    columns: "columns",
    rows: "rows",
    background: "Background",
    background_hint: "Image path (PNG/JPG); empty = dark background",
    clear: "Clear",

    editor_hint: "Click a tile to select it. Drag to move; drag its corner to resize.",
    add_tile: "Add tile",
    add: "Add",
    no_free_cell: "No free cell - enlarge the grid or shrink a tile.",
    overlap: "Tiles overlap (marked red).",

    tile: "Tile",
    no_tile: "Select a tile in the preview.",
    kind: "Kind",
    title: "Title",
    color: "Colour",
    reset: "Default",
    position: "Position (col, row)",
    size: "Size (w, h)",
    show: "Show",
    defaults_short: "Defaults",
    delete_tile: "Delete tile",
    duplicate: "Duplicate",
    sensor: "Sensor",
    sensor_search: "Search...",
    sensor_none: "(none selected)",
    sensor_needs_lhm: "The sensor list needs LibreHardwareMonitor running.",
    scale_max: "Graph scale",
    auto: "auto",
    adapter: "Network adapter",
    adapter_first: "(first connected)",

    general: "General settings",
    refresh: "Refresh [ms]",
    rotation: "Rotation [°]",
    brightness: "Brightness [%]",
    lhm_url: "LHM address",
    font: "Font",
    font_hint: "TTF/OTF file; empty = Segoe UI",
    lhm_ok: "LibreHardwareMonitor is running",
    lhm_missing: "LibreHardwareMonitor is not answering - CPU temperature from ACPI, no power or LHM sensors.",
    lhm_download: "Download LHM",

    application: "Application",
    language: "Language",
    autostart: "Start with Windows (in the tray)",
    close_to_tray: "Closing the window hides it to the tray",
    open_folder: "Open program folder",
    browse: "Browse…",
    style: "Style",
    lhm_section: "LibreHardwareMonitor",
    lhm_not_found: "LibreHardwareMonitor.exe: not found in the program folder",
    lhm_pick: "Locate LibreHardwareMonitor.exe…",
    lhm_task_on: "LHM autostart: set up",
    lhm_task_off: "LHM autostart: not set up",
    lhm_config_off: "The LHM web server is not enabled in its settings yet.",
    lhm_setup: "Set up and start LHM",
    lhm_setup_hint: "Enables the LHM web server (this computer only), adds an autostart with administrator rights and starts LHM. One UAC prompt; a running LHM is restarted.",
    lhm_remove: "Remove LHM autostart",
    lhm_run: "Start LHM",
    lhm_busy: "Waiting for administrator approval (UAC)…",
    lhm_done: "Done.",
    lhm_failed: "Failed",
    lhm_remote: "The LHM address points at another computer - LHM is not managed here.",
    tray_temps: "Temperatures in the tray",
    tray_temps_hint: "Separate icons with the CPU and GPU temperature next to the app icon.",
    no_reading: "no reading",
};

pub fn t(lang: Lang) -> &'static T {
    match lang {
        Lang::Pl => &PL,
        Lang::En => &EN,
    }
}

pub fn kind_name(lang: Lang, k: Kind) -> &'static str {
    match (lang, k) {
        (Lang::Pl, Kind::Cpu) => "Procesor (CPU)",
        (Lang::Pl, Kind::Gpu) => "Karta graficzna (GPU)",
        (Lang::Pl, Kind::Memory) => "Pamięć RAM",
        (Lang::Pl, Kind::Disks) => "Dyski",
        (Lang::Pl, Kind::Network) => "Sieć",
        (Lang::Pl, Kind::Frequency) => "Częstotliwości",
        (Lang::Pl, Kind::Clock) => "Zegar / data",
        (Lang::Pl, Kind::Hostname) => "Nazwa komputera",
        (Lang::Pl, Kind::Sensor) => "Czujnik LHM",
        (Lang::Pl, Kind::Fps) => "FPS w grze",
        (Lang::En, Kind::Cpu) => "Processor (CPU)",
        (Lang::En, Kind::Gpu) => "Graphics (GPU)",
        (Lang::En, Kind::Memory) => "Memory",
        (Lang::En, Kind::Disks) => "Disks",
        (Lang::En, Kind::Network) => "Network",
        (Lang::En, Kind::Frequency) => "Frequencies",
        (Lang::En, Kind::Clock) => "Clock / date",
        (Lang::En, Kind::Hostname) => "Hostname",
        (Lang::En, Kind::Sensor) => "LHM sensor",
        (Lang::En, Kind::Fps) => "Game FPS",
    }
}

/// Polish labels for `Kind::elements` ids (English labels come from the lib).
pub fn element_name(lang: Lang, id: &str, english: &'static str) -> &'static str {
    if lang == Lang::En {
        return english;
    }
    match id {
        "load" => "Utylizacja",
        "power" => "Moc",
        "temp" => "Temperatura",
        "clock" => "Częstotliwość",
        "threads" => "Liczba wątków",
        "graph" => "Wykres historii",
        "thread_bars" => "Paski wątków",
        "time" => "Godzina",
        "dedicated" => "Pamięć dedykowana",
        "shared" => "Pamięć współdzielona",
        "total" => "Pamięć GPU razem",
        "percent" => "Procent",
        "used" => "Zajęte / całość",
        "recv" => "Odbieranie",
        "send" => "Wysyłanie",
        "cpu" => "CPU",
        "gpu" => "GPU",
        "seconds" => "Sekundy",
        "date" => "Data",
        "uptime" => "Czas pracy",
        "app" => "Nazwa gry",
        "fps" => "FPS",
        "low" => "1% low",
        "frametime" => "Czas klatki",
        _ => english,
    }
}

/// The panel driver logs in English; translate its known messages.
pub fn driver_message(lang: Lang, msg: &str) -> String {
    if lang == Lang::En {
        return msg.to_string();
    }
    const MAP: [(&str, &str); 7] = [
        ("Connected: ", "Połączono: "),
        ("Reloaded ", "Przeładowano ustawienia: "),
        ("Panel lost: ", "Utracono połączenie z panelem: "),
        ("no Trofeo Vision panel found", "Nie znaleziono panelu Trofeo Vision"),
        ("Another usbdctl process is driving the panel - waiting for it to exit",
            "Panelem steruje inny proces usbdctl - czekam, aż się zakończy"),
        (" - retrying every 3 s", " - ponawiam co 3 s"),
        (" - keeping the previous settings", " - zostają poprzednie ustawienia"),
    ];
    let mut out = msg.to_string();
    for (en, pl) in MAP {
        out = out.replace(en, pl);
    }
    // "no panel found (looking for USB ...). Is it plugged in?" -> drop the English tail.
    if let Some(i) = out.find(" (looking for USB") {
        let tail = out[i..].find(" - ponawiam").map(|j| out[i + j..].to_string()).unwrap_or_default();
        out = format!("{}. Czy jest podłączony?{}", &out[..i], tail);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_driver_messages() {
        assert_eq!(
            driver_message(Lang::Pl, "Connected: Trofeo Vision 9.16\" 1920x462 (PM=65 SUB=5)"),
            "Połączono: Trofeo Vision 9.16\" 1920x462 (PM=65 SUB=5)"
        );
        let m = "no Trofeo Vision panel found (looking for USB 0416:5302, 0416:5408 or 0416:5409). Is it plugged in? - retrying every 3 s";
        assert_eq!(driver_message(Lang::Pl, m), "Nie znaleziono panelu Trofeo Vision. Czy jest podłączony? - ponawiam co 3 s");
        assert_eq!(driver_message(Lang::En, m), m);
    }
}

pub fn style_name(lang: Lang, s: usbdctl::config::Style) -> &'static str {
    use usbdctl::config::Style::*;
    let pl = lang == Lang::Pl;
    match s {
        Modern => if pl { "Nowoczesna" } else { "Modern" },
        Classic => if pl { "Klasyczna" } else { "Classic" },
        Light => if pl { "Jasna" } else { "Light" },
        Midnight => if pl { "Północ (granat)" } else { "Midnight" },
        Neon => "Neon",
        Retro => if pl { "Retro (sepia, papier)" } else { "Retro (sepia, paper)" },
        Brass => if pl { "Mosiądz (przyrządy)" } else { "Brass (instruments)" },
        Antique => if pl { "Antyczna (marmur)" } else { "Antique (marble)" },
        Pipboy => if pl { "Pip-Boy (zielony terminal)" } else { "Pip-Boy (green terminal)" },
        Vegas => if pl { "Vegas (żarówki, złoto)" } else { "Vegas (marquee bulbs)" },
        Material => "Material Design",
        Win2000 => "Windows 2000",
        Plasma => "KDE Plasma",
    }
}
