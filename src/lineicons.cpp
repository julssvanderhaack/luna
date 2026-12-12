// The line drawings of the "Files" icon style. Many are those of Folio,
// Omarchy's file manager (https://github.com/omacom/folio), under:
//
// MIT License
//
// Copyright (c) 2026 David Heinemeier Hansson
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//
// Theme watching and the translator follow Omacut and Monologue
// (MIT, David Heinemeier Hansson).

#include "lineicons.h"
#include <QHash>
#include <QStringList>
#include <algorithm>

namespace {
QString num(double v) { return QString::number(v, 'g', 6); }

QString circle(double cx, double cy, double r)
{
    return "M" + num(cx - r) + " " + num(cy) + "a" + num(r) + " " + num(r) + " 0 1 0 " + num(2 * r) + " 0a" + num(r) + " " + num(r)
           + " 0 1 0 " + num(-2 * r) + " 0";
}

// A rectangle whose corners are rounded by `rad` (quadratic curves).
QString box(double x, double y, double w, double h, double rad)
{
    if (rad <= 0) return "M" + num(x) + " " + num(y) + "h" + num(w) + "v" + num(h) + "h" + num(-w) + "z";
    const double x2 = x + w, y2 = y + h;
    return "M" + num(x + rad) + " " + num(y) + "H" + num(x2 - rad) + "Q" + num(x2) + " " + num(y) + " " + num(x2) + " " + num(y + rad) + "V"
           + num(y2 - rad) + "Q" + num(x2) + " " + num(y2) + " " + num(x2 - rad) + " " + num(y2) + "H" + num(x + rad) + "Q" + num(x) + " "
           + num(y2) + " " + num(x) + " " + num(y2 - rad) + "V" + num(y + rad) + "Q" + num(x) + " " + num(y) + " " + num(x + rad) + " "
           + num(y) + "Z";
}

QString page(double r)
{
    return r <= 0 ? "M6 3h8l4 4v14H6zM14 3v4h4" : "M8 3H14L18 7V19Q18 21 16 21H8Q6 21 6 19V5Q6 3 8 3ZM14 3v4h4";
}

QString folderBox(double r)
{
    return r <= 0 ? "M3 6h7l2 2h9v11H3z" : "M3 8Q3 6 5 6H10L12 8H19Q21 8 21 10V17Q21 19 19 19H5Q3 19 3 17Z";
}
} // namespace

QString LineIcons::path(const QString &n, bool rounded)
{
    const double r = rounded ? 2 : 0;
    // ---- Folio's own drawings
    if (n == "documents") return page(r) + "M9 12h6M9 16h6";
    if (n == "downloads") return "M12 4v11M7 10l5 5 5-5M4 20h16";
    if (n == "pictures" || n == "image") return box(3, 5, 18, 14, r) + "M3 16l5-5 4 4 3-3 6 6" + circle(16, 9, 1.5);
    if (n == "music") return "M9 17V5l11-2v12" + circle(6.5, 17, 2.5) + circle(17.5, 15, 2.5);
    if (n == "videos") return box(3, 5, 18, 14, r) + "M10 9v6l5-3z";
    if (n == "archive") return box(3, 4, 18, 16, r) + "M3 9h18M12 9v8M9.5 12h2.5M12 15h2.5";
    if (n == "disc") return circle(12, 12, 9) + circle(12, 12, 2.5) + "M6.7 10.6A5.5 5.5 0 0 1 10.6 6.7M17.3 13.4A5.5 5.5 0 0 1 13.4 17.3";
    if (n == "code" || n == "projects") return "M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 6l-3 12";
    if (n == "spreadsheet") return box(3, 4, 18, 16, r) + "M3 9.5h18M3 14.5h18M9 9.5v10.5M15 9.5v10.5";
    if (n == "presentation") return box(3, 4, 18, 12, r) + "M12 16v3M8 21l4-2 4 2M7.5 13v-2M12 13v-5M16.5 13v-3.5";
    if (n == "font") return "M5.5 20L12 4l6.5 16M7.5 15h9M4 20h3.5M16.5 20h3.5";
    if (n == "database")
        return "M4.5 6.5a7.5 2.5 0 1 0 15 0a7.5 2.5 0 1 0 -15 0M4.5 6.5v11M19.5 6.5v11M4.5 12a7.5 2.5 0 0 0 15 0M4.5 17.5a7.5 2.5 0 0 0 15 0";
    if (n == "package") return "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5";
    if (n == "executable") return box(3, 4, 18, 16, r) + "M7 10l3 2.5L7 15M12 15h5";
    if (n == "recent") return circle(12, 12, 9) + "M12 7v5l3 2";
    if (n == "trash") return "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13";
    if (n == "drive" || n == "disk" || n == "root") return box(3, 6, 18, 12, r) + "M7 14h2";
    if (n == "eject") return "M12 5l7 8H5zM5 18h14";
    if (n == "mount") return "M12 14l7-8H5zM5 18h14";
    if (n == "desktop" || n == "peer") return box(4, 4, 16, 11, r) + "M9 20h6M12 15v5";
    if (n == "network")
        return circle(12, 5, 2.5) + circle(5, 18, 2.5) + circle(19, 18, 2.5) + "M10.8 7.2L6.2 15.8M13.2 7.2l4.6 8.6M7.5 18h9";
    if (n == "folder" || n == "bookmark-folder") return folderBox(r);
    if (n == "back") return "M15 6l-6 6 6 6";
    if (n == "forward") return "M9 6l6 6-6 6";
    if (n == "filter") return "M4 5h16l-6 7v6l-4 2v-8z";
    if (n == "icons" || n == "grid") return box(4, 4, 6, 6, r / 2) + box(14, 4, 6, 6, r / 2) + box(4, 14, 6, 6, r / 2) + box(14, 14, 6, 6, r / 2);
    if (n == "list" || n == "menu") return "M4 6h16M4 12h16M4 18h16";
    if (n == "columns") return box(3, 4, 18, 16, r) + "M9 4v16M15 4v16";
    if (n == "sort") return "M6 4v16M3 17l3 3 3-3M12 11l3-7 3 7M13.2 8.4h3.6M12 14h6l-6 6h6";
    if (n == "play") return "M8 5v14l11-7z";
    if (n == "pause") return "M8 5v14M16 5v14";
    if (n == "open") return "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6";
    if (n == "audio") return "M4 10v4M8 7v10M12 4v16M16 8v8M20 11v2";
    if (n == "check") return "M5 12l5 5 9-10";
    if (n == "close") return "M6 6l12 12M18 6L6 18";
    // ---- Luna's, drawn the same way
    if (n == "up") return "M6 15l6-6 6 6";
    if (n == "chevron") return "M6 9l6 6 6-6";
    if (n == "search") return circle(11, 11, 6.5) + "M16 16l4.5 4.5";
    if (n == "zoomin") return circle(11, 11, 6.5) + "M16 16l4.5 4.5M8 11h6M11 8v6";
    if (n == "zoomout") return circle(11, 11, 6.5) + "M16 16l4.5 4.5M8 11h6";
    if (n == "compact") return "M4 6h7M13 6h7M4 12h7M13 12h7M4 18h7M13 18h7";
    if (n == "details") return box(3, 4, 18, 16, r) + "M3 9h18M3 14.5h18M10 9v11";
    if (n == "tree") return "M6 3v13Q6 19 9 19h3M6 8h6" + box(13, 5, 7, 6, r / 2) + box(13, 16, 7, 6, r / 2);
    if (n == "split") return box(3, 4, 18, 16, r) + "M12 4v16";
    if (n == "sidebar") return box(3, 4, 18, 16, r) + "M9 4v16";
    if (n == "refresh") return "M20 11A8 8 0 1 0 17.7 16.7M20 5v6h-6";
    if (n == "newfolder") return folderBox(r) + "M12 10.5v5M9.5 13h5";
    if (n == "plus" || n == "newtab" || n == "add" || n == "bookmark-add") return "M12 5v14M5 12h14";
    if (n == "terminal") return "M5 7l5 5-5 5M12 18h7";
    if (n == "settings") return "M4 7h9M17 7h3M4 17h3M11 17h9" + circle(15, 7, 2) + circle(9, 17, 2);
    if (n == "edit") return "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4";
    if (n == "copy") return box(8, 8, 12, 12, r) + "M16 8V4H4v12h4";
    if (n == "cut") return circle(6, 18, 2.5) + circle(18, 18, 2.5) + "M8.1 16.3L19 4M15.9 16.3L5 4";
    if (n == "paste") return box(5, 5, 14, 16, r) + "M9 5V3h6v2M9 11h6M9 15h4";
    if (n == "info") return circle(12, 12, 9) + "M12 11v6M12 7.5v.5";
    if (n == "lock") return box(5, 11, 14, 10, r) + "M8 11V8a4 4 0 0 1 8 0v3";
    if (n == "unlock") return box(5, 11, 14, 10, r) + "M8 11V8a4 4 0 0 1 7.5-2";
    if (n == "star" || n == "starred")
        return "M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z";
    if (n == "restore") return "M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3";
    if (n == "history") return "M3.5 12A8.5 8.5 0 1 0 6 6M3.5 4v4h4M12 7.5V12l3 2";
    if (n == "crumbs") return "M5 8l4 4-4 4M12 8l4 4-4 4";
    if (n == "hidden") return "M3 12Q7 6 12 6T21 12Q17 18 12 18T3 12" + circle(12, 12, 2.5) + "M4 4l16 16";
    if (n == "cancel") return circle(12, 12, 9) + "M5.6 5.6l12.8 12.8";
    if (n == "phone") return box(7, 3, 10, 18, r) + "M11 17.5h2";
    if (n == "git" || n == "branch") return circle(6, 6, 2) + circle(6, 18, 2) + circle(18, 6, 2) + "M6 8v8M18 8Q18 14 8 16.5";
    if (n == "home") return "M4 11l8-7 8 7M6 9.5V20h12V9.5M10 20v-5h4v5";
    if (n == "trash-full") return "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6";
    if (n == "usb") return box(9, 3, 6, 5, r / 2) + box(7, 8, 10, 13, r);
    if (n == "bookmark") return "M6 4h12v17l-6-4-6 4z";
    if (n == "cloud") return "M7 18A4.5 4.5 0 0 1 6.5 9A6 6 0 0 1 18 10.5A3.75 3.75 0 0 1 17.5 18Z";
    if (n == "dropbox") return "M7 4l5 3.2-5 3.2-5-3.2zM17 4l5 3.2-5 3.2-5-3.2zM7 10.4l5 3.2-5 3.2-5-3.2zM17 10.4l5 3.2-5 3.2-5-3.2zM7 18.4l5 3 5-3";
    if (n == "games") return box(3, 7, 18, 11, r) + "M7 12.5h4M9 10.5v4" + circle(15.5, 11.5, 0.8) + circle(17.5, 13.5, 0.8);
    if (n == "books") return "M5 4h13v14H7a2 2 0 0 0 0 4h11M5 4v16";
    if (n == "work") return box(3, 7, 18, 13, r) + "M9 7V5h6v2M3 12h18";
    if (n == "templates") return box(4, 4, 16, 16, r) + "M4 10h16M10 10v10";
    if (n == "public") return circle(12, 12, 9) + "M3 12h18M12 3Q17 7.5 12 21M12 3Q7 7.5 12 21";
    if (n == "file") return page(r);
    return {};
}

QString LineIcons::kindForMime(const QString &m)
{
    if (m == "inode/directory") return "folder";
    if (m.startsWith("image/")) return "pictures";
    if (m.startsWith("video/")) return "videos";
    if (m.startsWith("audio/")) return "music";
    if (m.startsWith("font/") || m.contains("font")) return "font";
    static const QHash<QString, QString> exact = [] {
        QHash<QString, QString> h;
        auto put = [&h](const QString &kind, const QStringList &list) {
            for (const QString &x : list) h.insert(x, kind);
        };
        put("documents", {"application/pdf", "application/msword", "application/vnd.ms-word", "application/rtf", "text/rtf", "application/epub+zip",
                          "application/vnd.apple.pages", "application/x-abiword", "application/x-fictionbook+xml",
                          "application/vnd.oasis.opendocument.text", "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                          "text/markdown", "text/x-log", "text/x-readme", "text/x-rst", "text/x-authors", "text/x-changelog", "text/x-copying"});
        put("spreadsheet", {"text/csv", "text/tab-separated-values", "application/vnd.ms-excel", "application/vnd.apple.numbers",
                            "application/x-gnumeric", "application/vnd.oasis.opendocument.spreadsheet",
                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"});
        put("presentation", {"application/vnd.ms-powerpoint", "application/vnd.apple.keynote", "application/vnd.oasis.opendocument.presentation",
                             "application/vnd.openxmlformats-officedocument.presentationml.presentation"});
        put("database", {"application/vnd.sqlite3", "application/x-sqlite3", "application/x-sqlite2", "application/vnd.ms-access",
                         "application/x-msaccess", "application/x-dbf", "application/x-lmdb"});
        put("package", {"application/x-rpm", "application/vnd.debian.binary-package", "application/x-alpm-package", "application/vnd.appimage",
                        "application/vnd.flatpak", "application/vnd.flatpak.ref", "application/vnd.flatpak.repo", "application/x-msi",
                        "application/vnd.snap"});
        put("disc", {"application/x-iso9660-image", "application/x-cd-image", "application/vnd.efi.img", "application/vnd.efi.iso",
                     "application/x-apple-diskimage", "application/x-qemu-disk", "application/x-vmdk-disk", "application/x-vhdx-disk",
                     "application/x-vhd-disk", "application/x-nrg", "application/x-cue", "application/x-raw-disk-image"});
        put("archive", {"application/zip", "application/x-tar", "application/gzip", "application/x-xz", "application/x-bzip2", "application/zstd",
                        "application/x-lz4", "application/x-lzip", "application/x-lzma", "application/x-7z-compressed", "application/vnd.rar",
                        "application/x-rar", "application/x-cpio", "application/x-compressed-tar", "application/x-xz-compressed-tar",
                        "application/x-zstd-compressed-tar", "application/x-bzip2-compressed-tar", "application/x-bzip-compressed-tar",
                        "application/java-archive"});
        put("executable", {"application/x-executable", "application/x-pie-executable", "application/x-sharedlib", "application/x-msdownload",
                           "application/x-dosexec", "application/x-mach-binary", "application/x-object", "application/x-shellscript",
                           "application/x-desktop"});
        put("code", {"application/json", "application/javascript", "application/xml", "application/x-yaml", "application/toml", "text/html",
                     "text/css", "text/javascript", "application/x-php", "application/sql"});
        return h;
    }();
    if (const auto it = exact.constFind(m); it != exact.constEnd()) return *it;
    if (m.startsWith("text/x-") || m.startsWith("text/rust") || m.contains("script") || m.contains("source")) return "code";
    if (m.startsWith("text/")) return "documents";
    return "file";
}

QByteArray LineIcons::svg(const QString &name, const QString &color, int px, bool rounded)
{
    QString d = path(name, rounded);
    if (d.isEmpty()) d = page(rounded ? 2 : 0);
    // Folio draws 1.6 px at 18-24 px; big tiles get a stroke that still reads.
    const double strokePx = std::clamp(px * 0.068, 1.4, 3.2);
    const double width = strokePx * 24.0 / std::max(1, px);
    const QString cap = rounded ? "round" : "square", join = rounded ? "round" : "miter";
    return QString("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path d=\"%1\" fill=\"none\" stroke=\"%2\" "
                   "stroke-width=\"%3\" stroke-linecap=\"%4\" stroke-linejoin=\"%5\"/></svg>")
        .arg(d, color, num(width), cap, join)
        .toUtf8();
}
