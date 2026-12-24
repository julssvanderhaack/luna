//! Tipos MIME (MOD-16…20) y clases de archivo (GRP-02).
//!
//! En Windows no hay shared-mime-info: tabla extensión→MIME propia y detección por
//! firma para los archivos sin extensión. Los grupos, colores y miniaturas dependen de
//! estos tipos.

pub const DIRECTORY: &str = "inode/directory";
pub const SYMLINK: &str = "inode/symlink";
pub const UNKNOWN: &str = "application/octet-stream";
pub const ZEROSIZE: &str = "application/x-zerosize";

/// Extensiones compuestas que se miran antes que la última.
const DOUBLE: &[(&str, &str)] = &[
    ("tar.gz", "application/x-compressed-tar"),
    ("tar.xz", "application/x-xz-compressed-tar"),
    ("tar.zst", "application/x-zstd-compressed-tar"),
    ("tar.bz2", "application/x-bzip2-compressed-tar"),
    ("tar.lz4", "application/x-lz4-compressed-tar"),
];

const TABLE: &[(&str, &str)] = &[
    // Imágenes
    ("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("jpe", "image/jpeg"),
    ("jfif", "image/jpeg"), ("gif", "image/gif"), ("webp", "image/webp"), ("bmp", "image/bmp"),
    ("ico", "image/vnd.microsoft.icon"), ("tif", "image/tiff"), ("tiff", "image/tiff"),
    ("svg", "image/svg+xml"), ("svgz", "image/svg+xml-compressed"), ("heic", "image/heif"),
    ("heif", "image/heif"), ("avif", "image/avif"), ("jxl", "image/jxl"), ("psd", "image/vnd.adobe.photoshop"),
    ("xcf", "image/x-xcf"), ("raw", "image/x-panasonic-raw"), ("cr2", "image/x-canon-cr2"),
    ("nef", "image/x-nikon-nef"), ("arw", "image/x-sony-arw"), ("dng", "image/x-adobe-dng"),
    ("tga", "image/x-tga"), ("dib", "image/bmp"), ("cur", "image/x-win-bitmap"), ("jxr", "image/jxr"), ("wdp", "image/jxr"),
    ("hdp", "image/jxr"), ("dds", "image/x-dds"), ("qoi", "image/qoi"), ("ppm", "image/x-portable-pixmap"),
    ("pgm", "image/x-portable-graymap"), ("pbm", "image/x-portable-bitmap"), ("pnm", "image/x-portable-anymap"),
    ("cr3", "image/x-canon-cr3"), ("orf", "image/x-olympus-orf"), ("rw2", "image/x-panasonic-rw2"),
    ("raf", "image/x-fuji-raf"), ("pef", "image/x-pentax-pef"), ("srw", "image/x-samsung-srw"),
    // Vídeo
    ("mp4", "video/mp4"), ("m4v", "video/mp4"), ("mkv", "video/x-matroska"), ("webm", "video/webm"),
    ("avi", "video/x-msvideo"), ("mov", "video/quicktime"), ("wmv", "video/x-ms-wmv"),
    ("flv", "video/x-flv"), ("mpg", "video/mpeg"), ("mpeg", "video/mpeg"), ("ts", "video/mp2t"),
    ("3gp", "video/3gpp"), ("ogv", "video/ogg"),
    // Audio
    ("mp3", "audio/mpeg"), ("flac", "audio/flac"), ("ogg", "audio/ogg"), ("oga", "audio/ogg"),
    ("opus", "audio/ogg"), ("wav", "audio/x-wav"), ("m4a", "audio/mp4"), ("aac", "audio/aac"),
    ("wma", "audio/x-ms-wma"), ("aiff", "audio/x-aiff"), ("mid", "audio/midi"), ("midi", "audio/midi"),
    // Documentos
    ("pdf", "application/pdf"), ("txt", "text/plain"), ("md", "text/markdown"), ("markdown", "text/markdown"),
    ("rtf", "application/rtf"), ("doc", "application/msword"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("docm", "application/vnd.ms-word.document.macroEnabled.12"),
    ("dot", "application/msword"), ("dotm", "application/vnd.ms-word.template.macroEnabled.12"),
    ("dotx", "application/vnd.openxmlformats-officedocument.wordprocessingml.template"),
    ("odt", "application/vnd.oasis.opendocument.text"), ("ott", "application/vnd.oasis.opendocument.text-template"),
    ("fodt", "application/vnd.oasis.opendocument.text-flat-xml"),
    ("odm", "application/vnd.oasis.opendocument.text-master"),
    ("otm", "application/vnd.oasis.opendocument.text-master-template"),
    ("oth", "application/vnd.oasis.opendocument.text-web"),
    ("odg", "application/vnd.oasis.opendocument.graphics"),
    ("otg", "application/vnd.oasis.opendocument.graphics-template"),
    ("fodg", "application/vnd.oasis.opendocument.graphics-flat-xml"),
    ("odf", "application/vnd.oasis.opendocument.formula"),
    ("odb", "application/vnd.oasis.opendocument.base"),
    ("epub", "application/epub+zip"),
    ("log", "text/x-log"), ("rst", "text/x-rst"), ("tex", "text/x-tex"),
    ("xls", "application/vnd.ms-excel"), ("xlt", "application/vnd.ms-excel"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("xltx", "application/vnd.openxmlformats-officedocument.spreadsheetml.template"),
    ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.12"),
    ("xltm", "application/vnd.ms-excel.template.macroEnabled.12"),
    ("xlsb", "application/vnd.ms-excel.sheet.binary.macroEnabled.12"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("ots", "application/vnd.oasis.opendocument.spreadsheet-template"),
    ("fods", "application/vnd.oasis.opendocument.spreadsheet-flat-xml"), ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("ppt", POWERPOINT), ("pps", POWERPOINT), ("pot", GETTEXT),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("ppsx", "application/vnd.openxmlformats-officedocument.presentationml.slideshow"),
    ("potx", "application/vnd.openxmlformats-officedocument.presentationml.template"),
    ("pptm", "application/vnd.ms-powerpoint.presentation.macroEnabled.12"),
    ("ppsm", "application/vnd.ms-powerpoint.slideshow.macroEnabled.12"),
    ("potm", "application/vnd.ms-powerpoint.template.macroEnabled.12"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("otp", "application/vnd.oasis.opendocument.presentation-template"),
    ("fodp", "application/vnd.oasis.opendocument.presentation-flat-xml"),
    ("sxi", "application/vnd.sun.xml.impress"), ("sti", "application/vnd.sun.xml.impress.template"),
    ("cbz", "application/vnd.comicbook+zip"), ("cbr", "application/vnd.comicbook-rar"),
    ("cb7", "application/x-cb7"), ("cbt", "application/x-cbt"),
    // Código y datos
    ("json", "application/json"), ("xml", "application/xml"), ("yaml", "application/x-yaml"),
    ("yml", "application/x-yaml"), ("toml", "application/toml"), ("ini", "text/plain"),
    ("cfg", "text/plain"), ("conf", "text/plain"), ("html", "text/html"), ("htm", "text/html"),
    ("css", "text/css"), ("js", "text/javascript"), ("mjs", "text/javascript"),
    ("tsx", "text/x-typescript"), ("jsx", "text/javascript"), ("rs", "text/rust"), ("c", "text/x-csrc"),
    ("h", "text/x-chdr"), ("cpp", "text/x-c++src"), ("cc", "text/x-c++src"), ("hpp", "text/x-c++hdr"),
    ("cs", "text/x-csharp"), ("java", "text/x-java"), ("kt", "text/x-kotlin"), ("go", "text/x-go"),
    ("py", "text/x-python3"), ("rb", "application/x-ruby"), ("php", "application/x-php"),
    ("pl", "application/x-perl"), ("lua", "text/x-lua"), ("sh", "application/x-shellscript"),
    ("bash", "application/x-shellscript"), ("ps1", "text/x-powershell"), ("bat", "application/x-bat"),
    ("cmd", "application/x-bat"), ("sql", "application/sql"), ("swift", "text/x-swift"),
    ("dart", "text/x-dart"), ("vue", "text/x-vue"), ("cmake", "text/x-cmake"), ("gradle", "text/x-gradle"),
    ("srt", "application/x-subrip"), ("pem", "application/x-pem-key"), ("asc", "application/pgp-keys"),
    ("gpg", "application/pgp-encrypted"), ("pgp", "application/pgp-encrypted"),
    ("desktop", "application/x-desktop"), ("url", "application/x-mswinurl"),
    // Comprimidos y discos
    ("zip", "application/zip"), ("7z", "application/x-7z-compressed"), ("rar", "application/vnd.rar"),
    ("tar", "application/x-tar"), ("gz", "application/gzip"), ("tgz", "application/x-compressed-tar"),
    ("xz", "application/x-xz"), ("bz2", "application/x-bzip2"), ("zst", "application/zstd"),
    ("lz4", "application/x-lz4"), ("cab", "application/vnd.ms-cab-compressed"), ("jar", "application/java-archive"),
    ("iso", "application/x-cd-image"), ("img", "application/x-raw-disk-image"),
    ("vhd", "application/x-vhd-disk"), ("vhdx", "application/x-vhdx-disk"), ("vmdk", "application/x-vmdk-disk"),
    ("dmg", "application/x-apple-diskimage"),
    // Programas y paquetes
    ("exe", "application/x-msdownload"), ("dll", "application/x-sharedlib"), ("msi", "application/x-msi"),
    ("msix", "application/x-msi"), ("appx", "application/x-msi"), ("com", "application/x-msdownload"),
    ("sys", "application/x-sharedlib"), ("lnk", "application/x-ms-shortcut"), ("apk", "application/vnd.android.package-archive"),
    ("deb", "application/vnd.debian.binary-package"), ("rpm", "application/x-rpm"), ("appimage", "application/vnd.appimage"),
    // Tipos de letra
    ("ttf", "font/ttf"), ("otf", "font/otf"), ("ttc", "font/collection"), ("woff", "font/woff"), ("woff2", "font/woff2"),
    // Bases de datos
    ("sqlite", "application/vnd.sqlite3"), ("db", "application/vnd.sqlite3"), ("mdb", "application/vnd.ms-access"),
    ("accdb", "application/vnd.ms-access"),
    // Otros
    ("torrent", "application/x-bittorrent"), ("old", "application/x-trash"), ("bak", "application/x-trash"),
];

/// Tipo por nombre (MOD-16, MOD-18). Sin extensión conocida → `application/octet-stream`.
pub fn from_name(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with('~') {
        return "application/x-trash";
    }
    // Los nombres que empiezan por punto y no tienen más puntos no tienen extensión.
    let body = lower.strip_prefix('.').unwrap_or(&lower);
    if !body.contains('.') {
        return match body {
            "readme" => "text/x-readme",
            "makefile" | "gnumakefile" => "text/x-makefile",
            "license" | "copying" => "text/x-copying",
            "authors" => "text/x-authors",
            "changelog" => "text/x-changelog",
            "dockerfile" => "text/x-dockerfile",
            _ => UNKNOWN,
        };
    }
    for (ext, mime) in DOUBLE {
        if body.ends_with(&format!(".{ext}")) {
            return mime;
        }
    }
    let ext = body.rsplit('.').next().unwrap_or("");
    TABLE.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m).unwrap_or(UNKNOWN)
}

/// Tipo por contenido para archivos sin extensión (paso 2 de MOD-08).
pub fn from_content(head: &[u8], len: u64) -> &'static str {
    if len == 0 {
        return ZEROSIZE;
    }
    let starts = |sig: &[u8]| head.starts_with(sig);
    if starts(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if starts(b"GIF8") {
        "image/gif"
    } else if starts(b"%PDF") {
        "application/pdf"
    } else if starts(b"PK\x03\x04") {
        "application/zip"
    } else if starts(b"7z\xBC\xAF\x27\x1C") {
        "application/x-7z-compressed"
    } else if starts(b"Rar!") {
        "application/vnd.rar"
    } else if starts(&[0x1F, 0x8B]) {
        "application/gzip"
    } else if starts(b"MZ") {
        "application/x-msdownload"
    } else if starts(b"\x7fELF") {
        "application/x-executable"
    } else if starts(b"#!") {
        "application/x-shellscript"
    } else if starts(b"SQLite format 3") {
        "application/vnd.sqlite3"
    } else if starts(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if starts(b"ID3") || starts(&[0xFF, 0xFB]) {
        "audio/mpeg"
    } else if starts(b"fLaC") {
        "audio/flac"
    } else if starts(b"OggS") {
        "audio/ogg"
    } else if head.get(4..8) == Some(b"ftyp") {
        "video/mp4"
    } else if looks_like_text(head) {
        "text/plain"
    } else {
        UNKNOWN
    }
}

/// Hay nombres que valen para dos cosas, y sin leer el archivo lo dice el tamaño. `.ts` es de vídeo
/// y de TypeScript: el vídeo va en trozos de 188 bytes, y el código no llega a ser tan grande.
/// `.pot` es de traducciones y de plantillas de PowerPoint: estas van en trozos de 512.
pub fn by_size(named: &'static str, size: u64) -> &'static str {
    let video = size > 8 << 20 || (size % 188 == 0 && size > 256 << 10);
    match named {
        "video/mp2t" if !video => TYPESCRIPT,
        GETTEXT if size > 2048 && size % 512 == 0 => POWERPOINT,
        _ => named,
    }
}

const TYPESCRIPT: &str = "text/x-typescript";
const GETTEXT: &str = "text/x-gettext-translation-template";
const POWERPOINT: &str = "application/vnd.ms-powerpoint";

/// El tipo de un archivo que se va a leer: el de su nombre, `named`, salvo que no diga nada o
/// valga para dos cosas (`.ts` y `.pot`: ver `by_size`).
pub fn of_file(path: &std::path::Path, named: &'static str) -> &'static str {
    use std::io::Read;
    let template = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pot"));
    let both = named == "video/mp2t" || named == TYPESCRIPT;
    if named != UNKNOWN && !both && !template {
        return named;
    }
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(512).read_to_end(&mut head));
    match read {
        Err(_) => named,
        // Lo que guardaban los Office de antes empieza siempre igual.
        Ok(_) if template => if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) { POWERPOINT } else { GETTEXT },
        // Cada trozo de un vídeo empieza por la misma señal.
        Ok(_) if both => if head.first() == Some(&0x47) && head.get(188) == Some(&0x47) { "video/mp2t" } else { TYPESCRIPT },
        Ok(_) => from_content(&head, head.len() as u64),
    }
}

/// Texto: sin bytes nulos (UTF-16 con BOM también vale, ver THB en Windows).
pub fn looks_like_text(head: &[u8]) -> bool {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    !head.is_empty() && !head.contains(&0) && std::str::from_utf8(&head[..head.len().min(512)]).is_ok()
}

/// Clase de archivo para agrupar (GRP-02) y colorear (TIL-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileClass {
    Folder,
    Image,
    Video,
    Music,
    Document,
    Spreadsheet,
    Presentation,
    Code,
    Archive,
    DiskImage,
    Package,
    Program,
    Font,
    Database,
    Other,
}

impl FileClass {
    pub const ALL: [FileClass; 15] = [
        FileClass::Folder, FileClass::Image, FileClass::Video, FileClass::Music, FileClass::Document,
        FileClass::Spreadsheet, FileClass::Presentation, FileClass::Code, FileClass::Archive,
        FileClass::DiskImage, FileClass::Package, FileClass::Program, FileClass::Font,
        FileClass::Database, FileClass::Other,
    ];

    /// Nombre del grupo, en español (se traduce en la interfaz).
    pub fn label(self) -> &'static str {
        match self {
            FileClass::Folder => "Carpetas",
            FileClass::Image => "Imágenes",
            FileClass::Video => "Vídeos",
            FileClass::Music => "Música",
            FileClass::Document => "Documentos",
            FileClass::Spreadsheet => "Hojas de cálculo",
            FileClass::Presentation => "Presentaciones",
            FileClass::Code => "Código",
            FileClass::Archive => "Comprimidos",
            FileClass::DiskImage => "Imágenes de disco",
            FileClass::Package => "Paquetes",
            FileClass::Program => "Programas",
            FileClass::Font => "Tipos de letra",
            FileClass::Database => "Bases de datos",
            FileClass::Other => "Otros",
        }
    }
}

/// Clase según el MIME (GRP-02).
pub fn class_of(mime: &str) -> FileClass {
    let own = mime.strip_prefix("application/");
    let app = |list: &[&str]| own.is_some_and(|m| list.contains(&m));
    let family = |list: &[&str]| own.is_some_and(|m| list.iter().any(|start| m.starts_with(start)));
    if mime == DIRECTORY {
        return FileClass::Folder;
    }
    if mime.starts_with("image/") {
        return FileClass::Image;
    }
    if mime.starts_with("video/") {
        return FileClass::Video;
    }
    if mime.starts_with("audio/") {
        return FileClass::Music;
    }
    if mime.starts_with("font/") || mime.contains("font") {
        return FileClass::Font;
    }
    if let Some(odf) = mime.strip_prefix("application/vnd.oasis.opendocument.") {
        return match odf.split('-').next() {
            Some("spreadsheet") => FileClass::Spreadsheet,
            Some("presentation") => FileClass::Presentation,
            Some("base" | "database") => FileClass::Database,
            _ => FileClass::Document,
        };
    }
    if app(&[
        "pdf", "msword", "rtf", "epub+zip", "vnd.apple.pages", "x-abiword", "x-fictionbook+xml",
        "vnd.openxmlformats-officedocument.wordprocessingml.document", "vnd.openxmlformats-officedocument.wordprocessingml.template",
    ]) || mime.starts_with("application/vnd.ms-word")
        || ["text/rtf", "text/markdown", "text/x-log", "text/x-readme", "text/x-rst", "text/x-authors", "text/x-changelog", "text/x-copying"].contains(&mime)
    {
        return FileClass::Document;
    }
    if ["text/csv", "text/tab-separated-values"].contains(&mime)
        || app(&["vnd.apple.numbers", "x-gnumeric"])
        || family(&["vnd.ms-excel", "vnd.openxmlformats-officedocument.spreadsheetml."])
    {
        return FileClass::Spreadsheet;
    }
    if app(&["vnd.apple.keynote"]) || family(&["vnd.ms-powerpoint", "vnd.openxmlformats-officedocument.presentationml.", "vnd.sun.xml.impress"]) {
        return FileClass::Presentation;
    }
    if app(&["vnd.sqlite3", "x-sqlite3", "x-sqlite2", "vnd.ms-access", "x-msaccess", "x-dbf", "x-lmdb"]) {
        return FileClass::Database;
    }
    if app(&["x-rpm", "vnd.debian.binary-package", "x-alpm-package", "vnd.appimage", "vnd.flatpak", "vnd.flatpak.ref", "vnd.flatpak.repo", "x-msi", "vnd.snap", "vnd.android.package-archive"]) {
        return FileClass::Package;
    }
    if app(&["x-iso9660-image", "x-cd-image", "vnd.efi.img", "vnd.efi.iso", "x-apple-diskimage", "x-qemu-disk", "x-vmdk-disk", "x-vhdx-disk", "x-vhd-disk", "x-nrg", "x-cue", "x-raw-disk-image"]) {
        return FileClass::DiskImage;
    }
    if app(&[
        "zip", "x-tar", "gzip", "x-xz", "x-bzip2", "zstd", "x-lz4", "x-lzip", "x-lzma", "x-7z-compressed", "vnd.rar", "x-rar",
        "x-cpio", "x-compressed-tar", "x-xz-compressed-tar", "x-zstd-compressed-tar", "x-bzip2-compressed-tar",
        "x-bzip-compressed-tar", "java-archive", "vnd.ms-cab-compressed", "vnd.comicbook+zip", "vnd.comicbook-rar", "x-cb7", "x-cbt",
    ]) {
        return FileClass::Archive;
    }
    if app(&["x-executable", "x-pie-executable", "x-sharedlib", "x-msdownload", "x-dosexec", "x-mach-binary", "x-object", "x-shellscript", "x-desktop", "x-bat", "x-ms-shortcut"]) {
        return FileClass::Program;
    }
    if app(&["json", "javascript", "xml", "x-yaml", "toml", "x-php", "sql", "x-ruby", "x-perl"])
        || ["text/html", "text/css", "text/javascript"].contains(&mime)
    {
        return FileClass::Code;
    }
    if mime.starts_with("text/x-") || mime.starts_with("text/rust") || mime.contains("script") || mime.contains("source") {
        return FileClass::Code;
    }
    if mime.starts_with("text/") {
        return FileClass::Document;
    }
    FileClass::Other
}

/// ¿Tiene «asomo» de texto (THB-30)?
pub fn is_texty(mime: &str) -> bool {
    const APPS: [&str; 18] = [
        "json", "xml", "x-yaml", "yaml", "toml", "javascript", "x-shellscript", "x-desktop", "sql", "x-php", "x-perl",
        "x-ruby", "x-mswinurl", "x-zerosize", "x-subrip", "x-pem-key", "pgp-keys", "x-bat",
    ];
    mime.starts_with("text/") || mime.strip_prefix("application/").is_some_and(|m| APPS.contains(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_18_ejemplos() {
        assert_eq!(from_name("README"), "text/x-readme");
        assert_eq!(from_name("Makefile"), "text/x-makefile");
        assert_eq!(from_name("X.JPG"), "image/jpeg");
        assert_eq!(from_name("a.tar.gz"), "application/x-compressed-tar");
        assert_eq!(from_name("x.old"), "application/x-trash");
        assert_eq!(from_name("x~"), "application/x-trash");
        assert_eq!(from_name(".bashrc"), UNKNOWN);
        assert_eq!(from_content(b"", 0), ZEROSIZE);
    }

    #[test]
    fn los_ts_son_codigo_o_video() {
        let named = from_name("a.ts");
        assert_eq!((by_size(named, 0), by_size(named, 900_000)), (TYPESCRIPT, TYPESCRIPT));
        assert_eq!((by_size(named, 188 * 5000), by_size(named, 100 << 20)), ("video/mp2t", "video/mp2t"));
        assert_eq!(by_size("text/plain", 100 << 20), "text/plain");
        // Al leerlo se sabe de verdad, también si el nombre engañaba.
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.ts");
        std::fs::write(&p, "export const a = 1; // a\u{f1}o").unwrap();
        assert_eq!((of_file(&p, "video/mp2t"), of_file(&p, TYPESCRIPT)), (TYPESCRIPT, TYPESCRIPT));
        let mut video = vec![0xFFu8; 188 * 3];
        (video[0], video[188], video[376]) = (0x47, 0x47, 0x47);
        std::fs::write(&p, &video).unwrap();
        assert_eq!((of_file(&p, "video/mp2t"), of_file(&p, TYPESCRIPT)), ("video/mp2t", "video/mp2t"));
        assert_eq!(of_file(&d.path().join("no está"), TYPESCRIPT), TYPESCRIPT);
    }

    #[test]
    fn grp_02_clases() {
        assert_eq!(class_of("image/png"), FileClass::Image);
        assert_eq!(class_of("text/plain"), FileClass::Document);
        assert_eq!(class_of("text/x-python3"), FileClass::Code);
        assert_eq!(class_of("application/x-compressed-tar"), FileClass::Archive);
        assert_eq!(class_of(DIRECTORY), FileClass::Folder);
        assert_eq!((class_of(from_name("a.cb7")), class_of(from_name("a.cbt"))), (FileClass::Archive, FileClass::Archive));
        assert_eq!((class_of(from_name("a.sql")), class_of(from_name("a.iso"))), (FileClass::Code, FileClass::DiskImage));
        let all = |names: &str, class| names.split(' ').for_each(|x| assert_eq!(class_of(from_name(&format!("a.{x}"))), class, "{x}"));
        all("ppt pps pptx ppsx potx pptm ppsm potm odp otp fodp sxi sti", FileClass::Presentation);
        all("xls xlt xlsx xltx xlsm xltm xlsb ods ots fods csv", FileClass::Spreadsheet);
        all("doc dot docx dotx docm dotm odt ott fodt rtf", FileClass::Document);
    }

    #[test]
    fn los_pot_son_traducciones_o_plantillas() {
        let named = from_name("a.pot");
        assert_eq!((by_size(named, 0), by_size(named, 5000), by_size(named, 512 * 40)), (GETTEXT, GETTEXT, POWERPOINT));
        // Al leerlo se sabe de verdad, también si el tamaño engañaba.
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.POT");
        std::fs::write(&p, "msgid \"\"\nmsgstr \"\"\n").unwrap();
        assert_eq!((of_file(&p, GETTEXT), of_file(&p, POWERPOINT)), (GETTEXT, GETTEXT));
        std::fs::write(&p, [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]).unwrap();
        assert_eq!((of_file(&p, GETTEXT), of_file(&p, POWERPOINT)), (POWERPOINT, POWERPOINT));
        // Los otros de PowerPoint no hace falta leerlos.
        assert_eq!(of_file(&d.path().join("a.ppt"), POWERPOINT), POWERPOINT);
    }
}
