//! The texts of this crate in English. The source language is Spanish
//! (GEN-11); what is not here is looked up in `luna-core`, and what is in
//! neither is shown as it is. The translations are those of
//! `i18n/luna_en_US.ts`.

use luna_core::i18n::Lang;

pub(crate) fn tr(lang: Lang, es: &'static str) -> &'static str {
    if lang == Lang::Es {
        return es;
    }
    match EN.iter().find(|(k, _)| *k == es) {
        Some((_, en)) => en,
        None => luna_core::i18n::tr(lang, es),
    }
}

pub(crate) const MONTHS_ES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
pub(crate) const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const SHORT_ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
const SHORT_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `d 'de' MMMM 'de' yyyy, HH:mm:ss` (PRO-22, PRO-33); in English
/// `MMMM d, yyyy, h:mm:ss AP`.
pub(crate) fn long_date(when: chrono::NaiveDateTime, lang: Lang) -> String {
    use chrono::{Datelike as _, Timelike as _};
    let m = when.month0() as usize;
    if lang == Lang::Es {
        format!(
            "{} de {} de {}, {:02}:{:02}:{:02}",
            when.day(),
            MONTHS_ES[m],
            when.year(),
            when.hour(),
            when.minute(),
            when.second()
        )
    } else {
        let (pm, h) = when.hour12();
        format!(
            "{} {}, {}, {h}:{:02}:{:02} {}",
            MONTHS_EN[m],
            when.day(),
            when.year(),
            when.minute(),
            when.second(),
            if pm { "PM" } else { "AM" }
        )
    }
}

/// `d MMM yyyy` (STA-05); in English `MMM d, yyyy`.
pub(crate) fn short_date(day: chrono::NaiveDate, lang: Lang) -> String {
    use chrono::Datelike as _;
    let m = day.month0() as usize;
    if lang == Lang::Es {
        format!("{} {} {}", day.day(), SHORT_ES[m], day.year())
    } else {
        format!("{} {}, {}", SHORT_EN[m], day.day(), day.year())
    }
}

/// From `i18n/luna_en_US.ts`.
const EN: &[(&str, &str)] = &[
    ("Cámara", "Camera"),
    ("Objetivo", "Lens"),
    ("Toma", "Shot"),
    ("Fecha de la foto", "Date Taken"),
    ("Exposición", "Exposure"),
    ("Apertura", "Aperture"),
    ("Distancia focal", "Focal Length"),
    ("Focal equivalente 35 mm", "35 mm Equivalent Focal Length"),
    ("Balance de blancos", "White Balance"),
    ("Orientación", "Orientation"),
    ("Ubicación", "Location"),
    ("Coordenadas", "Coordinates"),
    ("Altitud", "Altitude"),
    ("Imagen", "Image"),
    ("Formato", "Format"),
    ("Dimensiones", "Dimensions"),
    (" píxeles", " pixels"),
    ("Fotogramas", "Frames"),
    ("todas del %1", "all from %1"),
    ("del %1 al %2", "from %1 to %2"),
    ("fotos ", "photos "),
    ("volteada en horizontal", "flipped horizontally"),
    ("girada 180°", "rotated 180°"),
    ("volteada en vertical", "flipped vertically"),
    ("traspuesta", "transposed"),
    ("girada 90° (vertical)", "rotated 90° (portrait)"),
    ("transversa", "transverse"),
    ("girada 270° (vertical)", "rotated 270° (portrait)"),
    (" de ", " of "),
    ("Título", "Title"),
    ("Artista", "Artist"),
    ("Álbum", "Album"),
    ("Artista del álbum", "Album Artist"),
    ("Pista", "Track"),
    ("Género", "Genre"),
    ("Año", "Year"),
    ("Compositor", "Composer"),
    ("Contenedor", "Container"),
    ("Duración", "Duration"),
    ("Tasa de bits total", "Overall Bit Rate"),
    ("Fecha de codificación", "Encoded Date"),
    ("Aplicación", "Application"),
    ("Comentario", "Comment"),
    ("Vídeo", "Video"),
    ("Códec", "Codec"),
    ("Resolución", "Resolution"),
    ("Relación de aspecto", "Aspect Ratio"),
    ("Fotogramas por segundo", "Frames per Second"),
    ("Tasa de bits", "Bit Rate"),
    ("Profundidad de color", "Color Depth"),
    ("Canales", "Channels"),
    ("2 (estéreo)", "2 (stereo)"),
    ("Frecuencia de muestreo", "Sample Rate"),
    ("Profundidad", "Bit Depth"),
    ("Idioma", "Language"),
    ("Subtítulos", "Subtitles"),
    ("Pistas", "Tracks"),
    ("%1 · fragmento %2–%3", "%1 · fragment %2–%3"),
    ("Fragmento de %1 a %2", "Fragment from %1 to %2"),
    ("No tiene audio", "It has no audio"),
    ("Formato de audio desconocido", "Unknown audio format"),
    ("Pausa (P)", "Pause (P)"),
    ("Seguir (P)", "Resume (P)"),
    ("Escuchar otra vez (P)", "Listen again (P)"),
    ("Está cifrado: hace falta la contraseña.", "It's encrypted: the password is needed."),
    ("No está en el comprimido.", "It's not in the archive."),
    ("1 archivo", "1 file"),
    ("%1 archivos", "%1 files"),
    ("1 carpeta", "1 folder"),
    ("%1 carpetas", "%1 folders"),
    ("%1 sin comprimir", "%1 uncompressed"),
    ("solo los primeros %1", "only the first %1"),
    ("🔒 con contraseña", "🔒 password-protected"),
    (
        "Doble clic abre un archivo sin extraer el resto",
        "Double-click opens a file without extracting the rest",
    ),
    (
        "Comprimido cifrado: hace falta la contraseña para ver su contenido",
        "Encrypted archive: the password is needed to see its contents",
    ),
    ("No se puede leer el contenido.", "Can't read the contents."),
    ("\n\n… (solo los primeros 512 KB)", "\n\n… (first 512 KB only)"),
    ("Página %1 de %2  ·  RePág/AvPág para pasar", "Page %1 of %2  ·  PgUp/PgDn to turn"),
    ("No se puede mostrar (¿protegido?)", "Can't display it (protected?)"),
    ("Instala LibreOffice para ver las páginas", "Install LibreOffice to see the pages"),
    ("LibreOffice tardó demasiado.", "LibreOffice took too long."),
    ("LibreOffice no pudo abrirlo", "LibreOffice couldn't open it"),
    ("Preparando las páginas con LibreOffice…", "Preparing the pages with LibreOffice…"),
    ("Leyendo el contenido…", "Reading the contents…"),
    (
        "P pausa  ·  ←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar",
        "P pause  ·  ←/→ previous and next  ·  Enter open  ·  Space or Esc close",
    ),
    (
        "←/→ anterior y siguiente  ·  Intro abrir  ·  Espacio o Esc cerrar",
        "←/→ previous and next  ·  Enter open  ·  Space or Esc close",
    ),
    ("Leyendo metadatos…", "Reading metadata…"),
    ("Este archivo no tiene metadatos legibles.", "This file has no readable metadata."),
    // Not in Luna 1.5.1, which showed what exiv2 printed and read every
    // archive itself: texts of this crate alone.
    ("sin flash", "no flash"),
    ("disparado", "fired"),
    ("no disparado", "did not fire"),
    ("forzado", "forced"),
    ("desactivado", "off"),
    ("automático", "auto"),
    ("manual", "manual"),
    ("reducción de ojos rojos", "red-eye reduction"),
    (
        "Hace falta bsdtar (libarchive) para leer este formato.",
        "bsdtar (libarchive) is needed to read this format.",
    ),
];
